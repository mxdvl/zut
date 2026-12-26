//! A small safe layer over JavaScriptCore's C API.
//!
//! This is the only file that contains `unsafe`.

use std::{
    ffi::{c_char, c_int, c_void},
    fmt, ptr, slice,
};

mod ffi {
    use super::*;

    pub type Context = *const c_void;
    pub type Value = *const c_void;
    pub type Str = *mut c_void;
    pub type Callback =
        extern "C" fn(Context, Value, Value, usize, *const Value, *mut Value) -> Value;

    unsafe extern "C" {
        pub fn JSGlobalContextCreate(class: *const c_void) -> Context;
        pub fn JSGlobalContextRelease(context: Context);
        pub fn JSGlobalContextSetUnhandledRejectionCallback(
            context: Context,
            function: Value,
            exception: *mut Value,
        );

        pub fn JSEvaluateScript(
            context: Context,
            script: Str,
            this: Value,
            url: Str,
            first_line: c_int,
            exception: *mut Value,
        ) -> Value;
        pub fn JSObjectCallAsFunction(
            context: Context,
            function: Value,
            this: Value,
            count: usize,
            arguments: *const Value,
            exception: *mut Value,
        ) -> Value;
        pub fn JSObjectGetProperty(
            context: Context,
            object: Value,
            name: Str,
            exception: *mut Value,
        ) -> Value;
        pub fn JSObjectMakeFunctionWithCallback(
            context: Context,
            name: Str,
            callback: Callback,
        ) -> Value;

        pub fn JSValueMakeString(context: Context, string: Str) -> Value;
        pub fn JSValueMakeUndefined(context: Context) -> Value;
        pub fn JSValueToStringCopy(context: Context, value: Value, exception: *mut Value) -> Str;
        pub fn JSValueIsUndefined(context: Context, value: Value) -> bool;
        pub fn JSValueProtect(context: Context, value: Value);
        pub fn JSValueUnprotect(context: Context, value: Value);

        pub fn JSStringCreateWithCharacters(characters: *const u16, length: usize) -> Str;
        pub fn JSStringGetMaximumUTF8CStringSize(string: Str) -> usize;
        pub fn JSStringGetUTF8CString(string: Str, buffer: *mut c_char, size: usize) -> usize;
        pub fn JSStringRelease(string: Str);
    }
}

/// Something JavaScript threw: its message, then its stack if it has one.
#[derive(Debug)]
pub struct Exception(pub String);

impl fmt::Display for Exception {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for Exception {}

/// A JavaScript value, safe from the garbage collector until it is dropped.
pub struct Value<'c> {
    raw: ffi::Value,
    context: &'c Context,
}

impl Drop for Value<'_> {
    fn drop(&mut self) {
        unsafe { ffi::JSValueUnprotect(self.context.0, self.raw) }
    }
}

/// One JavaScript world, with its own globals.
pub struct Context(ffi::Context);

impl Context {
    pub fn new() -> Self {
        Self(unsafe { ffi::JSGlobalContextCreate(ptr::null()) })
    }

    /// Runs a script. `url` is the name it gets in stack traces.
    pub fn evaluate(&self, script: &str, url: &str) -> Result<Value<'_>, Exception> {
        let (script, url) = (Text::new(script), Text::new(url));
        self.catch(|exception| unsafe {
            ffi::JSEvaluateScript(self.0, script.0, ptr::null(), url.0, 1, exception)
        })
    }

    /// Calls a function. Promise callbacks that are ready run before it returns.
    pub fn call(&self, function: &Value, arguments: &[&Value]) -> Result<Value<'_>, Exception> {
        let arguments: Vec<ffi::Value> = arguments.iter().map(|argument| argument.raw).collect();
        self.catch(|exception| unsafe {
            ffi::JSObjectCallAsFunction(
                self.0,
                function.raw,
                ptr::null(),
                arguments.len(),
                arguments.as_ptr(),
                exception,
            )
        })
    }

    pub fn property(&self, object: &Value, name: &str) -> Result<Value<'_>, Exception> {
        let name = Text::new(name);
        self.catch(|exception| unsafe {
            ffi::JSObjectGetProperty(self.0, object.raw, name.0, exception)
        })
    }

    pub fn string(&self, text: &str) -> Value<'_> {
        let text = Text::new(text);
        self.keep(unsafe { ffi::JSValueMakeString(self.0, text.0) })
    }

    pub fn text(&self, value: &Value) -> String {
        to_text(self.0, value.raw)
    }

    /// Makes a function that hands its arguments, as strings, to `F`.
    pub fn function<F: Native>(&self, name: &str) -> Value<'_> {
        extern "C" fn callback<F: Native>(
            context: ffi::Context,
            _function: ffi::Value,
            _this: ffi::Value,
            count: usize,
            arguments: *const ffi::Value,
            _exception: *mut ffi::Value,
        ) -> ffi::Value {
            let arguments = match count {
                0 => Vec::new(),
                _ => unsafe { slice::from_raw_parts(arguments, count) }
                    .iter()
                    .map(|argument| to_text(context, *argument))
                    .collect(),
            };
            F::call(arguments);
            unsafe { ffi::JSValueMakeUndefined(context) }
        }

        let name = Text::new(name);
        self.keep(unsafe { ffi::JSObjectMakeFunctionWithCallback(self.0, name.0, callback::<F>) })
    }

    /// Calls `function(promise, reason)` for rejections that nobody handles.
    pub fn on_unhandled_rejection(&self, function: &Value) {
        let mut exception = ptr::null();
        unsafe {
            ffi::JSGlobalContextSetUnhandledRejectionCallback(self.0, function.raw, &mut exception)
        }
    }

    fn catch(
        &self,
        run: impl FnOnce(*mut ffi::Value) -> ffi::Value,
    ) -> Result<Value<'_>, Exception> {
        let mut exception = ptr::null();
        let value = run(&mut exception);

        match exception.is_null() {
            true => Ok(self.keep(value)),
            false => Err(self.exception(self.keep(exception))),
        }
    }

    fn exception(&self, thrown: Value) -> Exception {
        let message = self.text(&thrown);
        let stack = self
            .property(&thrown, "stack")
            .ok()
            .filter(|stack| !unsafe { ffi::JSValueIsUndefined(self.0, stack.raw) })
            .map(|stack| self.text(&stack));

        Exception([Some(message), stack].into_iter().flatten().collect::<Vec<_>>().join("\n"))
    }

    fn keep(&self, raw: ffi::Value) -> Value<'_> {
        unsafe { ffi::JSValueProtect(self.0, raw) };
        Value { raw, context: self }
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        unsafe { ffi::JSGlobalContextRelease(self.0) }
    }
}

/// A Rust function that JavaScript can call.
pub trait Native {
    fn call(arguments: Vec<String>);
}

/// JavaScriptCore's own string type, which has to be released by hand.
struct Text(ffi::Str);

impl Text {
    fn new(text: &str) -> Self {
        let units: Vec<u16> = text.encode_utf16().collect();
        Self(unsafe { ffi::JSStringCreateWithCharacters(units.as_ptr(), units.len()) })
    }
}

impl Drop for Text {
    fn drop(&mut self) {
        unsafe { ffi::JSStringRelease(self.0) }
    }
}

fn to_text(context: ffi::Context, value: ffi::Value) -> String {
    let string = unsafe { ffi::JSValueToStringCopy(context, value, ptr::null_mut()) };
    if string.is_null() {
        return "a value that can't be shown as text".to_string();
    }

    let string = Text(string);
    let mut buffer = vec![0u8; unsafe { ffi::JSStringGetMaximumUTF8CStringSize(string.0) }];
    let written =
        unsafe { ffi::JSStringGetUTF8CString(string.0, buffer.as_mut_ptr().cast(), buffer.len()) };
    // The last byte written is a NUL.
    buffer.truncate(written.saturating_sub(1));
    String::from_utf8_lossy(&buffer).into_owned()
}
