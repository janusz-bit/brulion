//! The Android host's side of JNI: the app's thread calling AtramentActivity
//! (`android/java/io/brulion/atrament/`) — the input method's editor and editable, the clipboard,
//! a URL, the share sheet, the file picker, AccessKit's view — and the activity calling back
//! (`nativeEdited`, `nativePicked`, registered here) into an inbox the host empties on its loop.
//!
//! The NativeActivity backend runs the app on android_main's thread; Java calls back on the UI
//! thread. Nothing here holds the app: the callbacks queue what came and wake the loop.

use std::ffi::c_void;
use std::sync::Mutex;

use accesskit_android::jni::objects::{GlobalRef, JClass, JObject, JObjectArray, JString, JValue};
use accesskit_android::jni::sys::{jint, jlong};
use accesskit_android::jni::{JNIEnv, JavaVM, NativeMethod};
use winit::platform::android::activity::AndroidApp;

/// What Java sent while the loop was busy.
#[derive(Debug)]
pub(crate) enum AndroidEvent {
    /// The input method's edit of the editable (UTF-16 offsets; -1: no composing region).
    Edited {
        text: String,
        selection: (i32, i32),
        composing: (i32, i32),
        serial: i32,
        /// The version of the field's text it was made on (the last restart's).
        version: i32,
    },
    /// A shortcut from the input method (cut, copy, paste, select all; Ctrl with a letter).
    Key(String),
    /// The file picker's answer for request `id`.
    Picked { id: u64, uris: Vec<String> },
}

struct Inbox {
    events: Vec<AndroidEvent>,
    wake: Option<Box<dyn Fn() + Send>>,
}

static INBOX: Mutex<Inbox> = Mutex::new(Inbox {
    events: Vec::new(),
    wake: None,
});

fn deliver(e: AndroidEvent) {
    let mut inbox = INBOX.lock().unwrap_or_else(|p| p.into_inner());
    inbox.events.push(e);
    if let Some(wake) = &inbox.wake {
        wake();
    }
}

/// What came from Java since the last call.
pub(crate) fn take_events() -> Vec<AndroidEvent> {
    std::mem::take(&mut INBOX.lock().unwrap_or_else(|p| p.into_inner()).events)
}

/// How the loop is woken when something comes.
pub(crate) fn set_wake(wake: impl Fn() + Send + 'static) {
    INBOX.lock().unwrap_or_else(|p| p.into_inner()).wake = Some(Box::new(wake));
}

/// The activity, as the app's thread calls it.
pub(crate) struct Jni {
    vm: JavaVM,
    activity: GlobalRef,
}

impl std::fmt::Debug for Jni {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Jni")
    }
}

impl Jni {
    /// The activity of `app` with the native methods registered on its class; none when it is
    /// not AtramentActivity (a plain NativeActivity: no input method, no services).
    pub(crate) fn new(app: &AndroidApp) -> Option<Jni> {
        // SAFETY: android-activity's pointer is the process's JavaVM, valid for its lifetime.
        #[allow(unsafe_code)]
        let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }.ok()?;
        let mut env = vm.attach_current_thread_permanently().ok()?;
        // SAFETY: android-activity's activity is a global reference it keeps for the process's
        // lifetime; it is only borrowed here (a global reference of our own made from it).
        #[allow(unsafe_code)]
        let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
        let class = env.get_object_class(&activity).ok()?;
        let methods = [
            NativeMethod {
                name: "nativeEdited".into(),
                sig: "(Ljava/lang/String;IIIIII)V".into(),
                fn_ptr: native_edited as *mut c_void,
            },
            NativeMethod {
                name: "nativeKey".into(),
                sig: "(Ljava/lang/String;)V".into(),
                fn_ptr: native_key as *mut c_void,
            },
            NativeMethod {
                name: "nativePicked".into(),
                sig: "(J[Ljava/lang/String;)V".into(),
                fn_ptr: native_picked as *mut c_void,
            },
        ];
        // (A plain NativeActivity has no such methods: no services.)
        if env.register_native_methods(&class, &methods).is_err() {
            let _ = env.exception_clear();
            return None;
        }
        let activity = env.new_global_ref(&activity).ok()?;
        Some(Jni { vm, activity })
    }

    /// Runs `f` with the thread's env in a local frame; a Java exception is cleared (none).
    fn call<T>(
        &self,
        f: impl FnOnce(&mut JNIEnv, &JObject) -> accesskit_android::jni::errors::Result<T>,
    ) -> Option<T> {
        let mut env = self.vm.attach_current_thread_permanently().ok()?;
        let r = env.with_local_frame(16, |env| f(env, self.activity.as_obj()));
        if r.is_err() && env.exception_check().unwrap_or(false) {
            let _ = env.exception_describe();
            let _ = env.exception_clear();
        }
        r.ok()
    }

    /// AtramentView, which AccessKit's delegate goes on, with the env to make the adapter with.
    pub(crate) fn with_view<T>(&self, f: impl FnOnce(&mut JNIEnv, &JObject) -> T) -> Option<T> {
        self.call(|env, a| {
            let view = env
                .call_method(a, "atramentView", "()Landroid/view/View;", &[])?
                .l()?;
            Ok(f(env, &view))
        })
    }

    /// A field takes text (EditorInfo's inputType and imeOptions; the keyboard shown) or none
    /// does (0).
    pub(crate) fn set_editor(&self, input_type: i32, ime_options: i32) {
        self.call(|env, a| {
            env.call_method(
                a,
                "setEditor",
                "(II)V",
                &[JValue::Int(input_type), JValue::Int(ime_options)],
            )?;
            Ok(())
        });
    }

    /// The editable's new state (UTF-16 offsets; -1: no composing region) unless the input
    /// method edited it after its edit `serial`; a restart's text is version `version`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn set_text_state(
        &self,
        text: &str,
        selection: (i32, i32),
        composing: (i32, i32),
        restart: bool,
        serial: i32,
        version: i32,
    ) {
        self.call(|env, a| {
            let t = env.new_string(text)?;
            env.call_method(
                a,
                "setTextState",
                "(Ljava/lang/String;IIIIZII)V",
                &[
                    JValue::Object(&t),
                    JValue::Int(selection.0),
                    JValue::Int(selection.1),
                    JValue::Int(composing.0),
                    JValue::Int(composing.1),
                    JValue::Bool(u8::from(restart)),
                    JValue::Int(serial),
                    JValue::Int(version),
                ],
            )?;
            Ok(())
        });
    }

    pub(crate) fn write_clipboard(&self, text: &str) {
        self.call(|env, a| {
            let t = env.new_string(text)?;
            env.call_method(
                a,
                "writeClipboard",
                "(Ljava/lang/String;)V",
                &[JValue::Object(&t)],
            )?;
            Ok(())
        });
    }

    pub(crate) fn read_clipboard(&self) -> Option<String> {
        self.call(|env, a| {
            let t = env
                .call_method(a, "readClipboard", "()Ljava/lang/String;", &[])?
                .l()?;
            string(env, t)
        })
        .flatten()
    }

    pub(crate) fn open_url(&self, url: &str) -> bool {
        self.call(|env, a| {
            let u = env.new_string(url)?;
            env.call_method(a, "openUrl", "(Ljava/lang/String;)Z", &[JValue::Object(&u)])?
                .z()
        })
        .unwrap_or(false)
    }

    pub(crate) fn share(&self, title: &str, text: &str, mime_type: &str, files: &[String]) -> bool {
        self.call(|env, a| {
            let (t, x, m) = (
                env.new_string(title)?,
                env.new_string(text)?,
                env.new_string(mime_type)?,
            );
            let f = strings(env, files)?;
            env.call_method(
                a,
                "share",
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;)Z",
                &[
                    JValue::Object(&t),
                    JValue::Object(&x),
                    JValue::Object(&m),
                    JValue::Object(&f),
                ],
            )?
            .z()
        })
        .unwrap_or(false)
    }

    /// The system's picker (kind: 0 a file, 1 files, 2 a folder, 3 a file to save); its answer
    /// comes as `AndroidEvent::Picked { id, .. }`.
    pub(crate) fn pick_files(&self, id: u64, kind: i32, mime_types: &[String], name: &str) -> bool {
        self.call(|env, a| {
            let m = strings(env, mime_types)?;
            let n = env.new_string(name)?;
            env.call_method(
                a,
                "pickFiles",
                "(JI[Ljava/lang/String;Ljava/lang/String;)V",
                &[
                    JValue::Long(id as jlong),
                    JValue::Int(kind),
                    JValue::Object(&m),
                    JValue::Object(&n),
                ],
            )?;
            Ok(())
        })
        .is_some()
    }

    /// The starting intent's string extra (a check's script).
    pub(crate) fn intent_extra(&self, name: &str) -> Option<String> {
        self.call(|env, a| {
            let n = env.new_string(name)?;
            let v = env
                .call_method(
                    a,
                    "intentExtra",
                    "(Ljava/lang/String;)Ljava/lang/String;",
                    &[JValue::Object(&n)],
                )?
                .l()?;
            string(env, v)
        })
        .flatten()
    }
}

fn string(env: &mut JNIEnv, o: JObject) -> accesskit_android::jni::errors::Result<Option<String>> {
    if o.is_null() {
        return Ok(None);
    }
    let s = JString::from(o);
    let r: String = env.get_string(&s)?.into();
    Ok(Some(r))
}

fn strings<'l>(
    env: &mut JNIEnv<'l>,
    items: &[String],
) -> accesskit_android::jni::errors::Result<JObjectArray<'l>> {
    let array = env.new_object_array(items.len() as jint, "java/lang/String", JObject::null())?;
    for (i, s) in items.iter().enumerate() {
        let j = env.new_string(s)?;
        env.set_object_array_element(&array, i as jint, j)?;
    }
    Ok(array)
}

extern "system" fn native_edited(
    mut env: JNIEnv,
    _class: JClass,
    text: JString,
    sel_start: jint,
    sel_end: jint,
    compose_start: jint,
    compose_end: jint,
    serial: jint,
    version: jint,
) {
    let text: String = env.get_string(&text).map(Into::into).unwrap_or_default();
    deliver(AndroidEvent::Edited {
        text,
        selection: (sel_start, sel_end),
        composing: (compose_start, compose_end),
        serial,
        version,
    });
}

extern "system" fn native_key(mut env: JNIEnv, _class: JClass, keystroke: JString) {
    if let Ok(k) = env.get_string(&keystroke) {
        deliver(AndroidEvent::Key(k.into()));
    }
}

extern "system" fn native_picked(mut env: JNIEnv, _class: JClass, id: jlong, uris: JObjectArray) {
    let n = env.get_array_length(&uris).unwrap_or(0);
    let mut out = Vec::new();
    for i in 0..n {
        if let Ok(o) = env.get_object_array_element(&uris, i)
            && let Ok(Some(s)) = string(&mut env, o)
        {
            out.push(s);
        }
    }
    deliver(AndroidEvent::Picked {
        id: id as u64,
        uris: out,
    });
}
