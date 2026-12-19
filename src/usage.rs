//! Cuánto usa cada app: ahora, entre dos muestras, y en total desde que se abrió.
//! macOS lleva la cuenta por proceso; no hace falta dejar nada corriendo de fondo.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Clone, Debug, PartialEq)]
pub struct Process {
    pub pid: i32,
    pub path: PathBuf,
    /// Tiempo de CPU desde que arrancó, en nanosegundos.
    pub cpu_ns: u64,
    pub memory: u64,
    /// Arranque, en segundos desde 1970.
    pub started: u64,
    pub written: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Window,
    MenuBar,
    Background,
    System,
}

/// Una app abierta según macOS: dónde está, cómo se muestra y su proceso principal.
#[derive(Clone, Debug)]
pub struct Running {
    pub bundle: PathBuf,
    pub name: String,
    pub kind: Kind,
    pub pid: i32,
}

#[derive(Clone, Debug)]
pub struct App {
    pub name: String,
    /// La app o el ejecutable, para su icono y para el Finder.
    pub path: PathBuf,
    pub kind: Kind,
    pub processes: usize,
    /// Por ciento de un núcleo, como el Monitor de Actividad.
    pub cpu_now: f32,
    pub memory: u64,
    pub cpu_ns: u64,
    pub started: u64,
    pub written: u64,
    /// Proceso al que se le puede pedir que salga.
    pub pid: Option<i32>,
}

pub struct Sample {
    pub processes: Vec<Process>,
    pub at: Instant,
}

/// Los procesos de esta cuenta. Los del sistema piden permisos de administrador.
pub fn sample() -> Sample {
    let mut pids = vec![0i32; 16_384];
    // SAFETY: se pasa el tamaño en bytes de `pids`; el núcleo devuelve cuántos escribió.
    let count = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), (pids.len() * 4) as i32) };
    pids.truncate(count.max(0) as usize);
    let (numer, denom) = timebase();
    // SAFETY: getuid no falla.
    let me = unsafe { libc::getuid() };
    let processes = pids.into_iter().filter_map(|pid| process(pid, me, numer, denom)).collect();
    Sample { processes, at: Instant::now() }
}

fn process(pid: i32, me: libc::uid_t, numer: u64, denom: u64) -> Option<Process> {
    // SAFETY: cada estructura es de datos simples, se informa su tamaño y solo se usa si el núcleo la llenó.
    unsafe {
        let mut info: libc::proc_bsdinfo = std::mem::zeroed();
        let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
        if libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) != size || info.pbi_uid != me {
            return None;
        }
        let mut usage: libc::rusage_info_v4 = std::mem::zeroed();
        if libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V4, (&raw mut usage).cast()) != 0 {
            return None;
        }
        let mut path = vec![0u8; 4096];
        let length = libc::proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32);
        path.truncate(length.max(0) as usize);
        // En Apple Silicon los tiempos vienen en tics del reloj del procesador, no en nanosegundos.
        let ticks = usage.ri_user_time + usage.ri_system_time;
        Some(Process {
            pid,
            path: PathBuf::from(String::from_utf8_lossy(&path).into_owned()),
            cpu_ns: (ticks as u128 * numer as u128 / denom.max(1) as u128) as u64,
            memory: usage.ri_phys_footprint,
            started: info.pbi_start_tvsec,
            written: usage.ri_diskio_byteswritten,
        })
    }
}

fn timebase() -> (u64, u64) {
    unsafe extern "C" {
        fn mach_timebase_info(info: *mut [u32; 2]) -> i32;
    }
    let mut info = [1u32, 1];
    // SAFETY: solo escribe numerador y denominador en el arreglo que se le pasa.
    unsafe { mach_timebase_info(&mut info) };
    (info[0] as u64, info[1] as u64)
}

/// La app dueña de un ejecutable: la `.app` más externa de su ruta, para juntar los ayudantes con su app.
pub fn bundle_of(path: &Path) -> Option<PathBuf> {
    let mut bundle = PathBuf::new();
    for part in path {
        bundle.push(part);
        if part.to_string_lossy().ends_with(".app") {
            return Some(bundle);
        }
    }
    None
}

/// Junta los procesos por app y calcula el uso de CPU entre `before` y `now`.
pub fn group(now: &Sample, before: Option<&Sample>, running: &[Running]) -> Vec<App> {
    let previous: HashMap<i32, &Process> = before.map_or_else(HashMap::new, |b| b.processes.iter().map(|p| (p.pid, p)).collect());
    let elapsed = before.map_or(0, |b| now.at.duration_since(b.at).as_nanos() as u64).max(1);
    let mut apps: HashMap<PathBuf, App> = HashMap::new();
    for process in &now.processes {
        // Chrome se ejecuta desde una copia temporal para poder actualizarse: va con su app por el nombre.
        let named = |r: &&Running| process.path.file_name().is_some_and(|n| n.to_string_lossy() == r.name);
        let bundle = bundle_of(&process.path).or_else(|| running.iter().find(named).map(|r| r.bundle.clone()));
        let key = bundle.clone().unwrap_or_else(|| process.path.clone());
        let app = apps.entry(key.clone()).or_insert_with(|| {
            let open = running.iter().find(|r| Some(&r.bundle) == bundle.as_ref());
            // /usr/local y /opt son de Homebrew y de lo que instalas tú, no de macOS.
            let path = &process.path;
            let system = ["/System", "/usr", "/bin", "/sbin"].iter().any(|p| path.starts_with(p)) && !path.starts_with("/usr/local");
            let label = |path: &Path| path.file_stem().or(path.file_name()).map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            App {
                name: open.map_or_else(|| label(&key), |r| r.name.clone()),
                path: key.clone(),
                kind: open.map_or(if system { Kind::System } else { Kind::Background }, |r| r.kind),
                processes: 0,
                cpu_now: 0.0,
                memory: 0,
                cpu_ns: 0,
                started: process.started,
                written: 0,
                pid: open.map(|r| r.pid),
            }
        });
        let spent = match previous.get(&process.pid) {
            Some(old) => process.cpu_ns.saturating_sub(old.cpu_ns),
            None if before.is_some() => process.cpu_ns.min(elapsed),
            None => 0,
        };
        app.cpu_now += (spent as f64 / elapsed as f64 * 100.0) as f32;
        app.processes += 1;
        app.memory += process.memory;
        app.cpu_ns += process.cpu_ns;
        app.written += process.written;
        app.started = app.started.min(process.started);
    }
    apps.into_values().collect()
}

/// Memoria física del equipo y la que macOS sacó a disco porque no alcanzaba.
pub fn memory() -> (u64, u64) {
    let read = |name: &str, out: *mut libc::c_void, size: usize| {
        let name = std::ffi::CString::new(name).unwrap();
        let mut size = size;
        // SAFETY: `out` apunta a una variable del tamaño indicado.
        unsafe { libc::sysctlbyname(name.as_ptr(), out, &mut size, std::ptr::null_mut(), 0) == 0 }
    };
    let mut total = 0u64;
    read("hw.memsize", (&raw mut total).cast(), 8);
    // SAFETY: xsw_usage es de datos simples.
    let mut swap: libc::xsw_usage = unsafe { std::mem::zeroed() };
    let swapped = if read("vm.swapusage", (&raw mut swap).cast(), std::mem::size_of::<libc::xsw_usage>()) { swap.xsu_used } else { 0 };
    (total, swapped)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn process(pid: i32, path: &str, cpu_s: u64, memory: u64) -> Process {
        Process { pid, path: path.into(), cpu_ns: cpu_s * 1_000_000_000, memory, started: 1_000 + pid as u64, written: 0 }
    }

    #[test]
    fn junta_los_ayudantes_con_su_app_y_mide_la_cpu_entre_muestras() {
        let chrome = "/Applications/Google Chrome.app";
        let helper = format!(
            "{chrome}/Contents/Frameworks/Google Chrome Framework.framework/Helpers/Google Chrome Helper.app/Contents/MacOS/Google Chrome Helper"
        );
        let at = Instant::now();
        let before = Sample {
            processes: vec![process(1, &format!("{chrome}/Contents/MacOS/Google Chrome"), 100, 0), process(2, &helper, 50, 0)],
            at,
        };
        let mut now = Sample { processes: before.processes.clone(), at: at + Duration::from_secs(2) };
        now.processes[0].cpu_ns += 1_000_000_000;
        now.processes[0].memory = 300;
        now.processes[1].memory = 200;
        now.processes.push(process(3, "/usr/local/bin/node", 0, 50));
        now.processes.push(process(
            5,
            "/private/var/folders/x/code_sign_clone/Google Chrome.app.bundle/Contents/MacOS/Google Chrome",
            0,
            0,
        ));
        now.processes.push(process(4, "/System/Library/PrivateFrameworks/X.framework/photoanalysisd", 7, 10));
        let running = [Running { bundle: chrome.into(), name: "Google Chrome".into(), kind: Kind::Window, pid: 1 }];

        let mut apps = group(&now, Some(&before), &running);
        apps.sort_by(|a, b| a.name.cmp(&b.name));

        let chrome = &apps[0];
        assert_eq!((chrome.name.as_str(), chrome.processes, chrome.memory, chrome.pid), ("Google Chrome", 3, 500, Some(1)));
        assert!((chrome.cpu_now - 50.0).abs() < 0.1, "{}", chrome.cpu_now);
        assert_eq!(chrome.cpu_ns, 151_000_000_000);
        assert_eq!((apps[1].name.as_str(), apps[1].kind), ("node", Kind::Background));
        assert_eq!(apps[2].kind, Kind::System);
    }

    #[test]
    fn mide_los_procesos_de_verdad() {
        let me = std::process::id() as i32;
        let sample = sample();
        let own = sample.processes.iter().find(|p| p.pid == me).expect("este proceso");
        assert!(own.memory > 1_000_000 && own.started > 1_700_000_000);
        let (total, _) = memory();
        assert!(total > 1_000_000_000);
    }
}
