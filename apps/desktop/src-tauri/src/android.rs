//! Android 内容 URI → 只读 FD 的桥（仅 Android 编译）。
//!
//! 发送线程在读取 `content://` 条目时调用这里：经 `ndk_context` 拿到 JavaVM 与 Activity
//! 上下文，在后台线程 attach 后调用 Kotlin `SafBridge.openFd(context, uri)`；Kotlin 用
//! `ContentResolver.openFileDescriptor(uri, "r")` 打开并 `detachFd()` 把所有权交给 Rust。
//! 不经过 WebView 主线程，适合逐文件调用。

use std::sync::Arc;
use lanpipe_net::FdOpener;

#[cfg(target_os = "android")]
use std::sync::OnceLock;

#[cfg(target_os = "android")]
static OPENER: OnceLock<Arc<dyn FdOpener>> = OnceLock::new();

/// 进程级 FD 打开器；仅在 Android 上返回 `Some`。
pub fn opener() -> Option<Arc<dyn FdOpener>> {
    #[cfg(target_os = "android")]
    {
        Some(OPENER.get_or_init(|| Arc::new(AndroidFdOpener)).clone())
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}

#[cfg(target_os = "android")]
struct AndroidFdOpener;

#[cfg(target_os = "android")]
impl FdOpener for AndroidFdOpener {
    fn open(&self, uri: &str) -> Result<i32, String> {
        open_fd(uri)
    }
}

#[cfg(target_os = "android")]
fn open_fd(uri: &str) -> Result<i32, String> {
    use jni::objects::{JObject, JValue};
    use jni::JavaVM;

    let ctx = ndk_context::android_context();
    let vm =
        unsafe { JavaVM::from_raw(ctx.vm().cast()) }.map_err(|e| format!("获取 JavaVM 失败: {e}"))?;
    let mut env = vm
        .attach_current_thread_permanently()
        .map_err(|e| format!("附加 JNI 线程失败: {e}"))?;
    // 本地引用随 AutoLocal 释放；调用期间保持有效。
    let raw_ctx = unsafe { JObject::from_raw(ctx.context() as jni::sys::jobject) };
    let ctx_ref = env
        .new_local_ref(&raw_ctx)
        .map_err(|e| format!("复制上下文引用失败: {e}"))?;
    let context = env.auto_local(ctx_ref);
    let jstr = env
        .new_string(uri)
        .map_err(|e| format!("创建 JNI 字符串失败: {e}"))?;
    let juri = env.auto_local(jstr);
    // 原生线程上 FindClass 走系统类加载器，找不到应用类；改从 Context 的应用类加载器加载。
    let jname = env
        .new_string("com.lanpipe.desktop.SafBridge")
        .map_err(|e| format!("创建 JNI 字符串失败: {e}"))?;
    let jname = env.auto_local(jname);
    let loader = env
        .call_method(&context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])
        .and_then(|v| v.l())
        .map_err(|e| format!("获取类加载器失败: {e}"))?;
    let loader = env.auto_local(loader);
    let class_obj = env
        .call_method(
            &loader,
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[JValue::Object(&*jname)],
        )
        .and_then(|v| v.l())
        .map_err(|e| format!("加载 SafBridge 失败: {e}"))?;
    let class = env.auto_local(jni::objects::JClass::from(class_obj));
    let args = [JValue::Object(&*context), JValue::Object(juri.as_ref())];
    match env.call_static_method(
        class,
        "openFd",
        "(Landroid/content/Context;Ljava/lang/String;)I",
        &args,
    ) {
        Ok(v) => v.i().map_err(|e| format!("openFd 返回值无效: {e}")),
        Err(e) => Err(java_exception_message(&mut env, &e)),
    }
}

/// 取出挂起的 Java 异常文本；没有异常时退回 JNI 错误描述。
#[cfg(target_os = "android")]
fn java_exception_message(env: &mut jni::JNIEnv<'_>, fallback: &jni::errors::Error) -> String {
    use jni::objects::JString;

    let base = format!("{fallback}");
    let Ok(ex) = env.exception_occurred() else {
        return base;
    };
    let ex = env.auto_local(ex);
    let _ = env.exception_clear();
    let text = env
        .call_method(&ex, "toString", "()Ljava/lang/String;", &[])
        .ok()
        .and_then(|v| v.l().ok())
        .and_then(|obj| {
            // 借用 Java 返回的 String 句柄读取文本；本地引用由 AutoLocal 释放。
            let js = unsafe { JString::from_raw(obj.as_raw()) };
            env.get_string(&js)
                .ok()
                .map(|s| s.to_string_lossy().into_owned())
        })
        .unwrap_or_default();
    if text.is_empty() {
        base
    } else {
        text
    }
}
