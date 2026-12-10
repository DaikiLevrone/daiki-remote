//! Windows SCM host for the native, read-only Daiki agent candidate.
//! Registered service mode only; NEVER installs, replaces, or starts a service.
//! Screen capture and transfer operations remain disabled by the operation gate.
#![cfg(windows)]

use std::{
    ffi::c_void,
    ptr,
    sync::{
        atomic::{AtomicBool, AtomicIsize, Ordering},
        OnceLock,
    },
};

const SERVICE_NAME: &str = "DaikiRemoteMCP";
const SERVICE_WIN32_OWN_PROCESS: u32 = 0x10;
const SERVICE_STOPPED: u32 = 1;
const SERVICE_START_PENDING: u32 = 2;
const SERVICE_STOP_PENDING: u32 = 3;
const SERVICE_RUNNING: u32 = 4;
const SERVICE_ACCEPT_STOP: u32 = 1;
const SERVICE_ACCEPT_SHUTDOWN: u32 = 4;
const SERVICE_CONTROL_STOP: u32 = 1;
const SERVICE_CONTROL_INTERROGATE: u32 = 4;
const SERVICE_CONTROL_SHUTDOWN: u32 = 5;
const ERROR_CALL_NOT_IMPLEMENTED: u32 = 120;

type Worker = fn(&str, &AtomicBool) -> Result<(), String>;
static CONFIG_PATH: OnceLock<String> = OnceLock::new();
static ACTIVE_SERVICE_NAME: OnceLock<String> = OnceLock::new();
static SERVICE_WORKER: OnceLock<Worker> = OnceLock::new();
static STATUS_HANDLE: AtomicIsize = AtomicIsize::new(0);
pub(crate) static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);

#[repr(C)]
struct ServiceStatus {
    service_type: u32,
    current_state: u32,
    controls_accepted: u32,
    win32_exit_code: u32,
    service_specific_exit_code: u32,
    checkpoint: u32,
    wait_hint: u32,
}
#[repr(C)]
struct ServiceTableEntry {
    name: *mut u16,
    main: Option<unsafe extern "system" fn(u32, *mut *mut u16)>,
}

#[link(name = "Advapi32")]
extern "system" {
    fn StartServiceCtrlDispatcherW(table: *const ServiceTableEntry) -> i32;
    fn RegisterServiceCtrlHandlerExW(
        service_name: *const u16,
        handler: Option<unsafe extern "system" fn(u32, u32, *mut c_void, *mut c_void) -> u32>,
        context: *mut c_void,
    ) -> *mut c_void;
    fn SetServiceStatus(handle: *mut c_void, status: *const ServiceStatus) -> i32;
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}
fn report(state: u32, exit_code: u32) {
    let handle = STATUS_HANDLE.load(Ordering::Acquire) as *mut c_void;
    if handle.is_null() {
        return;
    }
    let status = ServiceStatus {
        service_type: SERVICE_WIN32_OWN_PROCESS,
        current_state: state,
        controls_accepted: if state == SERVICE_RUNNING {
            SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN
        } else {
            0
        },
        win32_exit_code: exit_code,
        service_specific_exit_code: 0,
        checkpoint: if matches!(state, SERVICE_START_PENDING | SERVICE_STOP_PENDING) { 1 } else { 0 },
        wait_hint: if matches!(state, SERVICE_START_PENDING | SERVICE_STOP_PENDING) { 20_000 } else { 0 },
    };
    // SAFETY: the handle originates from SCM registration. This is a valid
    // repr(C) status structure whose lifetime covers the FFI invocation.
    unsafe {
        let _ = SetServiceStatus(handle, &status);
    }
}

unsafe extern "system" fn on_control(
    control: u32,
    _event_type: u32,
    _event_data: *mut c_void,
    _context: *mut c_void,
) -> u32 {
    match control {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
            STOP_REQUESTED.store(true, Ordering::Release);
            report(SERVICE_STOP_PENDING, 0);
            0
        }
        SERVICE_CONTROL_INTERROGATE => 0,
        _ => ERROR_CALL_NOT_IMPLEMENTED,
    }
}

unsafe extern "system" fn service_main(_argc: u32, _argv: *mut *mut u16) {
    let Some(service_name)=ACTIVE_SERVICE_NAME.get() else{return;};
    let name = wide(service_name);
    // SAFETY: SCM callback and null-terminated service name are valid;
    // this process does not install or change service configuration.
    let handle = unsafe {
        RegisterServiceCtrlHandlerExW(name.as_ptr(), Some(on_control), ptr::null_mut())
    };
    if handle.is_null() {
        return;
    }
    STATUS_HANDLE.store(handle as isize, Ordering::Release);
    report(SERVICE_START_PENDING, 0);
    if STOP_REQUESTED.load(Ordering::Acquire) {
        report(SERVICE_STOPPED, 0);
        return;
    }
    let (Some(config), Some(worker)) = (CONFIG_PATH.get(), SERVICE_WORKER.get()) else {
        report(SERVICE_STOPPED, 1);
        return;
    };
    report(SERVICE_RUNNING, 0);
    let exit_code = if worker(config, &STOP_REQUESTED).is_ok() { 0 } else { 1 };
    report(SERVICE_STOPPED, exit_code);
}

/// A distinct Windows service for the autonomous personal engine.
/// Separate SCM identity and separate TLS transport from MCP.
#[cfg(feature="native-jobs-qa")]
pub(crate) fn run_personal(config:&str,worker:Worker)->Result<(),String>{
    run_named("DaikiRemote2Personal",config,worker)
}

/// Called only with the explicit '--service CONFIG_PATH' argument by SCM.
/// Returns an error when launched outside Service Control Manager.
pub(crate) fn run(config: &str, worker: Worker) -> Result<(), String> {
    run_named(SERVICE_NAME,config,worker)
}
#[cfg(feature="native-jobs-qa")]
pub(crate) fn run_qa(config:&str,worker:Worker)->Result<(),String>{
    run_named("DaikiRustQa640",config,worker)
}
fn run_named(name:&str,config:&str,worker:Worker)->Result<(),String>{
    ACTIVE_SERVICE_NAME.set(name.to_owned()).map_err(|_|"service_name_already_set")?;
    if config.is_empty() {
        return Err("service_config_required".into());
    }
    CONFIG_PATH.set(config.to_owned()).map_err(|_| "service_config_already_set")?;
    SERVICE_WORKER.set(worker).map_err(|_| "service_worker_already_set")?;
    STOP_REQUESTED.store(false, Ordering::Release);
    let mut name = wide(name);
    let table = [
        ServiceTableEntry {
            name: name.as_mut_ptr(),
            main: Some(service_main),
        },
        ServiceTableEntry {
            name: ptr::null_mut(),
            main: None,
        },
    ];
    // SAFETY: the service table, name and callback remain valid until the
    // dispatcher returns, and the trailing null entry terminates the array.
    if unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) } == 0 {
        return Err("service_dispatcher_unavailable".into());
    }
    Ok(())
}
