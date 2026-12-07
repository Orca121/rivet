//! Measurement probe for M0 evidence, per guide section 8.1.
//!
//! Modes:
//!   probe sample --pid N --interval-ms 10 --duration-ms 2000 --out FILE.jsonl [--gpu]
//!   probe frames --in frame_deltas_ms.txt --out report.txt
//!
//! The sampler uses a release build. It reads the OS high-water marks at a
//! target interval of 10 ms or less and writes every raw sample to disk. GPU
//! allocation is a separate field. A spin tail keeps the real interval within
//! the target, and the actual interval is recorded in every sample.

use std::env;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let result = run(&args);
    if let Err(e) = result {
        eprintln!("ERROR: {e}");
        std::process::exit(2);
    }
}

fn run(args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        return Err(usage());
    }
    match args[0].as_str() {
        "sample" => run_sample(parse_opts(&args[1..])?),
        "frames" => run_frames(parse_opts(&args[1..])?),
        "--help" | "-h" => {
            println!("{}", usage());
            Ok(())
        }
        other => Err(format!("unknown mode '{other}'\n\n{}", usage())),
    }
}

fn usage() -> String {
    "probe sample --pid N --interval-ms 10 --duration-ms 2000 --out FILE.jsonl [--gpu] [--tree]\n\
     probe frames --in FILE.txt --out FILE.txt\n\n\
     --pid 0 samples this process. --gpu enables the DXGI video-memory query on\n\
     Windows or the DRM fdinfo counters on Linux; leave it off in a session\n\
     without a display. --tree also sums every descendant process, which is the\n\
     conservative process tree bound."
        .to_string()
}

struct Opts {
    values: std::collections::HashMap<String, String>,
    flags: std::collections::HashSet<String>,
}

fn parse_opts(args: &[String]) -> Result<Opts, String> {
    let mut values = std::collections::HashMap::new();
    let mut flags = std::collections::HashSet::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "--gpu" || a == "--tree" {
            flags.insert(a.trim_start_matches("--").to_string());
            i += 1;
            continue;
        }
        if !a.starts_with("--") {
            return Err(format!("unexpected argument '{a}'"));
        }
        let key = a.trim_start_matches("--").to_string();
        let val = args.get(i + 1).cloned().ok_or_else(|| format!("missing value for {a}"))?;
        values.insert(key, val);
        i += 2;
    }
    Ok(Opts { values, flags })
}

impl Opts {
    fn val(&self, key: &str) -> Result<&str, String> {
        self.values.get(key).map(|s| s.as_str()).ok_or_else(|| format!("missing --{key}"))
    }
    fn num<T: std::str::FromStr>(&self, key: &str) -> Result<T, String> {
        self.val(key)?.parse::<T>().map_err(|_| format!("invalid number for --{key}"))
    }
    fn has(&self, key: &str) -> bool {
        self.flags.contains(key)
    }
}

fn run_sample(o: Opts) -> Result<(), String> {
    let pid: u32 = o.num("pid")?;
    let effective_pid = if pid == 0 { std::process::id() } else { pid };
    let interval_ms: u64 = o.num("interval-ms").unwrap_or(10);
    let duration_ms: u64 = o.num("duration-ms").unwrap_or(2000);
    let out = PathBuf::from(o.val("out")?);
    if interval_ms == 0 {
        return Err("--interval-ms must be greater than zero".to_string());
    }
    let file = File::create(&out).map_err(|e| format!("cannot create {}: {e}", out.display()))?;
    let mut w = BufWriter::new(file);

    #[cfg(windows)]
    let sampler = win::Sampler::new(pid, o.has("gpu"), o.has("tree"))?;
    #[cfg(not(windows))]
    let sampler = other::Sampler::new(pid, o.has("gpu"), o.has("tree"))?;

    let interval = Duration::from_micros(interval_ms * 1000);
    let total = Duration::from_millis(duration_ms);
    let start = Instant::now();
    let mut next = start;
    let mut prev_ts = 0.0f64;
    let mut n = 0u64;
    while n == 0 || Instant::now().duration_since(start) < total {
        precise_sleep(next);
        let now = Instant::now();
        let ts_ms = now.duration_since(start).as_secs_f64() * 1000.0;
        let actual_interval_ms = if n == 0 { ts_ms } else { ts_ms - prev_ts };
        let mem = sampler.memory();
        let gpu = sampler.gpu();
        let tree = sampler.tree();
        write_sample(&mut w, effective_pid, ts_ms, actual_interval_ms, &mem, &gpu, &tree)?;
        prev_ts = ts_ms;
        n += 1;
        next += interval;
        if next < now {
            next = now + interval;
        }
    }
    w.flush().map_err(|e| e.to_string())?;
    eprintln!("wrote {n} raw samples to {}", out.display());
    Ok(())
}

fn precise_sleep(deadline: Instant) {
    let now = Instant::now();
    if deadline <= now {
        return;
    }
    let remaining = deadline - now;
    if remaining > Duration::from_millis(2) {
        std::thread::sleep(remaining - Duration::from_millis(2));
    }
    while Instant::now() < deadline {
        std::hint::spin_loop();
    }
}

#[derive(Clone, Copy)]
pub struct MemSample {
    pub working_set: u64,
    pub peak_working_set: u64,
    pub pagefile: u64,
    pub peak_pagefile: u64,
    pub private: u64,
}

pub struct GpuSample {
    pub budget: u64,
    pub current_usage: u64,
}

#[derive(Clone, Copy)]
pub struct TreeSample {
    pub process_count: u32,
    pub skipped: u32,
    pub working_set_sum: u64,
    pub peak_working_set_sum: u64,
    pub peak_pagefile_sum: u64,
    pub max_process_peak_working_set: u64,
}

/// Descendants of `root` in a `(pid, parent_pid)` map. The root is included.
/// A parent cycle cannot loop, because a pid enters the result once.
fn descendants(rows: &[(u32, u32)], root: u32) -> Vec<u32> {
    let mut result = vec![root];
    let mut i = 0;
    while i < result.len() {
        let parent = result[i];
        for &(pid, ppid) in rows {
            if ppid == parent && !result.contains(&pid) {
                result.push(pid);
            }
        }
        i += 1;
    }
    result
}

fn write_sample<W: Write>(
    w: &mut W,
    pid: u32,
    ts_ms: f64,
    actual_interval_ms: f64,
    mem: &Result<MemSample, String>,
    gpu: &Result<GpuSample, String>,
    tree: &Result<TreeSample, String>,
) -> Result<(), String> {
    fn esc(s: &str) -> String {
        s.replace('\\', "\\\\").replace('"', "\\\"")
    }
    let (ws, pws, pf, ppf, priv_b, mem_err) = match mem {
        Ok(m) => (
            m.working_set.to_string(),
            m.peak_working_set.to_string(),
            m.pagefile.to_string(),
            m.peak_pagefile.to_string(),
            m.private.to_string(),
            "null".to_string(),
        ),
        Err(e) => (
            "null".into(),
            "null".into(),
            "null".into(),
            "null".into(),
            "null".into(),
            format!("\"{}\"", esc(e)),
        ),
    };
    let (g_budget, g_usage, gpu_err) = match gpu {
        Ok(g) => (g.budget.to_string(), g.current_usage.to_string(), "null".to_string()),
        Err(e) => ("null".into(), "null".into(), format!("\"{}\"", esc(e))),
    };
    let (t_count, t_skipped, t_ws, t_peak_ws, t_peak_pf, t_max_peak, tree_err) = match tree {
        Ok(t) => (
            t.process_count.to_string(),
            t.skipped.to_string(),
            t.working_set_sum.to_string(),
            t.peak_working_set_sum.to_string(),
            t.peak_pagefile_sum.to_string(),
            t.max_process_peak_working_set.to_string(),
            "null".to_string(),
        ),
        Err(e) => (
            "null".into(),
            "null".into(),
            "null".into(),
            "null".into(),
            "null".into(),
            "null".into(),
            format!("\"{}\"", esc(e)),
        ),
    };
    writeln!(
        w,
        "{{\"ts_ms\":{ts_ms:.3},\"actual_interval_ms\":{actual_interval_ms:.3},\"pid\":{pid},\
\"working_set_bytes\":{ws},\"peak_working_set_bytes\":{pws},\"pagefile_bytes\":{pf},\
\"peak_pagefile_bytes\":{ppf},\"private_bytes\":{priv_b},\"mem_error\":{mem_err},\
\"gpu_local_budget_bytes\":{g_budget},\"gpu_local_current_usage_bytes\":{g_usage},\"gpu_error\":{gpu_err},\
\"tree_process_count\":{t_count},\"tree_skipped\":{t_skipped},\"tree_working_set_sum_bytes\":{t_ws},\
\"tree_peak_working_set_sum_bytes\":{t_peak_ws},\"tree_peak_pagefile_sum_bytes\":{t_peak_pf},\
\"max_process_peak_working_set_bytes\":{t_max_peak},\"tree_error\":{tree_err}}}"
    )
    .map_err(|e| e.to_string())
}

fn run_frames(o: Opts) -> Result<(), String> {
    let input = PathBuf::from(o.val("in")?);
    let out = PathBuf::from(o.val("out")?);
    let f = File::open(&input).map_err(|e| format!("cannot open {}: {e}", input.display()))?;
    let mut deltas = Vec::new();
    for line in BufReader::new(f).lines() {
        let line = line.map_err(|e| e.to_string())?;
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let v: f64 = t.parse().map_err(|_| format!("not a number: {t}"))?;
        deltas.push(v);
    }
    let s = frame_stats(&deltas);
    let report = format!(
        "frame_time_report\n\
         source: {}\n\
         percentile_method: nearest_rank\n\
         samples: {}\n\
         min_ms: {:.4}\n\
         mean_ms: {:.4}\n\
         p50_ms: {:.4}\n\
         p95_ms: {:.4}\n\
         p99_ms: {:.4}\n\
         max_ms: {:.4}\n\
         p95_threshold_ms: 16.7\n\
         p99_threshold_ms: 33.4\n\
         p95_pass: {}\n\
         p99_pass: {}\n",
        input.display(),
        s.count,
        s.min,
        s.mean,
        s.p50,
        s.p95,
        s.p99,
        s.max,
        s.p95 <= 16.7,
        s.p99 <= 33.4,
    );
    std::fs::write(&out, &report).map_err(|e| e.to_string())?;
    print!("{report}");
    Ok(())
}

pub struct FrameStats {
    pub count: usize,
    pub min: f64,
    pub mean: f64,
    pub p50: f64,
    pub p95: f64,
    pub p99: f64,
    pub max: f64,
}

/// Nearest-rank percentile over sorted samples.
pub fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return f64::NAN;
    }
    let rank = (p / 100.0 * sorted.len() as f64).ceil() as usize;
    sorted[rank.saturating_sub(1).min(sorted.len() - 1)]
}

pub fn frame_stats(deltas: &[f64]) -> FrameStats {
    if deltas.is_empty() {
        return FrameStats {
            count: 0,
            min: f64::NAN,
            mean: f64::NAN,
            p50: f64::NAN,
            p95: f64::NAN,
            p99: f64::NAN,
            max: f64::NAN,
        };
    }
    let mut sorted = deltas.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let sum: f64 = sorted.iter().sum();
    FrameStats {
        count: sorted.len(),
        min: sorted[0],
        mean: sum / sorted.len() as f64,
        p50: percentile(&sorted, 50.0),
        p95: percentile(&sorted, 95.0),
        p99: percentile(&sorted, 99.0),
        max: sorted[sorted.len() - 1],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_rank_percentile() {
        let s = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0];
        assert_eq!(percentile(&s, 50.0), 5.0);
        assert_eq!(percentile(&s, 95.0), 10.0);
        assert_eq!(percentile(&s, 99.0), 10.0);
        assert_eq!(percentile(&s, 10.0), 1.0);
        assert!(percentile(&[], 95.0).is_nan());
    }

    #[test]
    fn frame_stats_known_values() {
        let s = frame_stats(&[10.0; 100]);
        assert_eq!(s.count, 100);
        assert_eq!(s.p95, 10.0);
        assert_eq!(s.p99, 10.0);
        assert_eq!(s.mean, 10.0);
    }

    #[test]
    fn frame_stats_detects_slow_tail() {
        let mut v = vec![8.0; 98];
        v.push(40.0);
        v.push(40.0);
        let s = frame_stats(&v);
        assert_eq!(s.p95, 8.0);
        assert_eq!(s.p99, 40.0);
        assert!(s.p99 > 33.4);
    }

    #[test]
    fn descendants_includes_root_and_grandchildren() {
        let rows = [(10, 1), (11, 10), (12, 10), (13, 11), (20, 1)];
        let mut d = descendants(&rows, 10);
        d.sort_unstable();
        assert_eq!(d, vec![10, 11, 12, 13]);
    }

    #[test]
    fn descendants_stops_on_parent_cycle() {
        let rows = [(10, 11), (11, 10)];
        let mut d = descendants(&rows, 10);
        d.sort_unstable();
        assert_eq!(d, vec![10, 11]);
    }
}

#[cfg(windows)]
mod win {
    use super::{descendants, GpuSample, MemSample, TreeSample};
    use std::cell::RefCell;
    use std::ffi::{c_char, c_void};
    use std::time::{Duration, Instant};

    /// The process list changes slower than the 10 ms sample cadence. One
    /// enumeration per 100 ms keeps the sample interval inside the guide target.
    const ROWS_TTL: Duration = Duration::from_millis(100);

    #[repr(C)]
    struct ProcessMemoryCountersEx {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
        private_usage: usize,
    }

    type GetMemInfo = unsafe extern "system" fn(*mut c_void, *mut ProcessMemoryCountersEx, u32) -> i32;

    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(desired: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn CloseHandle(h: *mut c_void) -> i32;
        fn GetCurrentProcessId() -> u32;
        fn LoadLibraryA(name: *const c_char) -> *mut c_void;
        fn GetProcAddress(h: *mut c_void, name: *const c_char) -> *const c_void;
        fn FreeLibrary(h: *mut c_void) -> i32;
        fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> *mut c_void;
        fn Process32FirstW(snapshot: *mut c_void, entry: *mut ProcessEntry32W) -> i32;
        fn Process32NextW(snapshot: *mut c_void, entry: *mut ProcessEntry32W) -> i32;
    }

    #[repr(C)]
    struct ProcessEntry32W {
        dw_size: u32,
        cnt_usage: u32,
        th32_process_id: u32,
        th32_default_heap_id: usize,
        th32_module_id: u32,
        cnt_threads: u32,
        th32_parent_process_id: u32,
        pc_pri_class_base: i32,
        dw_flags: u32,
        sz_exe_file: [u16; 260],
    }

    fn process_rows() -> Result<Vec<(u32, u32)>, String> {
        const TH32CS_SNAPPROCESS: u32 = 0x2;
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snapshot as isize == -1 {
            return Err("CreateToolhelp32Snapshot failed".to_string());
        }
        let mut rows = Vec::new();
        let mut entry: ProcessEntry32W = unsafe { std::mem::zeroed() };
        entry.dw_size = std::mem::size_of::<ProcessEntry32W>() as u32;
        let mut ok = unsafe { Process32FirstW(snapshot, &mut entry) };
        while ok != 0 {
            rows.push((entry.th32_process_id, entry.th32_parent_process_id));
            ok = unsafe { Process32NextW(snapshot, &mut entry) };
        }
        unsafe { CloseHandle(snapshot) };
        Ok(rows)
    }

    type ProcessRows = Vec<(u32, u32)>;
    type RowsCache = RefCell<Option<(Instant, ProcessRows)>>;

    pub struct Sampler {
        handle: *mut c_void,
        mem_module: *mut c_void,
        get_mem: GetMemInfo,
        gpu: Result<Gpu, String>,
        pid: u32,
        tree: bool,
        rows: RowsCache,
    }

    impl Sampler {
        pub fn new(pid: u32, with_gpu: bool, with_tree: bool) -> Result<Self, String> {
            let pid = if pid == 0 { unsafe { GetCurrentProcessId() } } else { pid };
            const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
            let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
            if handle.is_null() {
                return Err(format!("OpenProcess failed for pid {pid}"));
            }
            let mem_module = unsafe { LoadLibraryA(c"kernel32.dll".as_ptr()) };
            let f = unsafe { GetProcAddress(mem_module, c"K32GetProcessMemoryInfo".as_ptr()) };
            if f.is_null() {
                return Err("K32GetProcessMemoryInfo is unavailable".to_string());
            }
            let get_mem: GetMemInfo = unsafe { std::mem::transmute(f) };
            let gpu = if with_gpu {
                Gpu::new()
            } else {
                Err("GPU query not requested (pass --gpu)".to_string())
            };
            Ok(Sampler {
                handle,
                mem_module,
                get_mem,
                gpu,
                pid,
                tree: with_tree,
                rows: RefCell::new(None),
            })
        }

        pub fn memory(&self) -> Result<MemSample, String> {
            let mut c: ProcessMemoryCountersEx = unsafe { std::mem::zeroed() };
            c.cb = std::mem::size_of::<ProcessMemoryCountersEx>() as u32;
            let ok = unsafe { (self.get_mem)(self.handle, &mut c, c.cb) };
            if ok == 0 {
                return Err("K32GetProcessMemoryInfo failed".to_string());
            }
            Ok(MemSample {
                working_set: c.working_set_size as u64,
                peak_working_set: c.peak_working_set_size as u64,
                pagefile: c.pagefile_usage as u64,
                peak_pagefile: c.peak_pagefile_usage as u64,
                private: c.private_usage as u64,
            })
        }

        pub fn gpu(&self) -> Result<GpuSample, String> {
            self.gpu.as_ref().map_err(|e| e.clone())?.sample()
        }

        pub fn tree(&self) -> Result<TreeSample, String> {
            if !self.tree {
                return Err("process tree sampling not requested (pass --tree)".to_string());
            }
            let rows = {
                let mut cache = self.rows.borrow_mut();
                let stale = match cache.as_ref() {
                    Some((at, _)) => at.elapsed() >= ROWS_TTL,
                    None => true,
                };
                if stale {
                    *cache = Some((Instant::now(), process_rows()?));
                }
                cache.as_ref().map(|(_, r)| r.clone()).unwrap_or_default()
            };
            let mut t = TreeSample {
                process_count: 0,
                skipped: 0,
                working_set_sum: 0,
                peak_working_set_sum: 0,
                peak_pagefile_sum: 0,
                max_process_peak_working_set: 0,
            };
            for pid in descendants(&rows, self.pid) {
                match self.process_memory(pid) {
                    Some(m) => {
                        t.process_count += 1;
                        t.working_set_sum += m.working_set;
                        t.peak_working_set_sum += m.peak_working_set;
                        t.peak_pagefile_sum += m.peak_pagefile;
                        t.max_process_peak_working_set = t.max_process_peak_working_set.max(m.peak_working_set);
                    }
                    None => t.skipped += 1,
                }
            }
            Ok(t)
        }

        fn process_memory(&self, pid: u32) -> Option<MemSample> {
            const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
            let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
            if handle.is_null() {
                return None;
            }
            let mut c: ProcessMemoryCountersEx = unsafe { std::mem::zeroed() };
            c.cb = std::mem::size_of::<ProcessMemoryCountersEx>() as u32;
            let ok = unsafe { (self.get_mem)(handle, &mut c, c.cb) };
            unsafe { CloseHandle(handle) };
            if ok == 0 {
                return None;
            }
            Some(MemSample {
                working_set: c.working_set_size as u64,
                peak_working_set: c.peak_working_set_size as u64,
                pagefile: c.pagefile_usage as u64,
                peak_pagefile: c.peak_pagefile_usage as u64,
                private: c.private_usage as u64,
            })
        }
    }

    impl Drop for Sampler {
        fn drop(&mut self) {
            unsafe {
                if !self.handle.is_null() {
                    CloseHandle(self.handle);
                }
                if !self.mem_module.is_null() {
                    FreeLibrary(self.mem_module);
                }
            }
        }
    }

    #[repr(C)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    const IID_IDXGIFACTORY1: Guid = Guid {
        data1: 0x770a_ae78,
        data2: 0xf26f,
        data3: 0x4dba,
        data4: [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87],
    };
    const IID_IDXGIADAPTER3: Guid = Guid {
        data1: 0x6459_67a4,
        data2: 0x1392,
        data3: 0x4310,
        data4: [0xa7, 0x98, 0x80, 0x53, 0xce, 0x3e, 0x93, 0xfd],
    };

    #[repr(C)]
    #[derive(Default)]
    struct VideoMemoryInfo {
        budget: u64,
        current_usage: u64,
        available_for_reservation: u64,
        current_reservation: u64,
    }

    // First thirteen COM vtable slots. Slot 12 is EnumAdapters1 on a DXGI
    // factory and QueryVideoMemoryInfo on an IDXGIAdapter3.
    #[repr(C)]
    struct Vtbl13 {
        q0: usize,
        q1: usize,
        q2: usize,
        q3: usize,
        q4: usize,
        q5: usize,
        q6: usize,
        q7: usize,
        q8: usize,
        q9: usize,
        q10: usize,
        q11: usize,
        q12: usize,
    }

    type CreateFactory = unsafe extern "system" fn(*const Guid, *mut *mut c_void) -> i32;
    type QueryInterface = unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32;
    type Release = unsafe extern "system" fn(*mut c_void) -> u32;
    type EnumAdapters1 = unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32;
    type QueryVideoMemoryInfo = unsafe extern "system" fn(*mut c_void, u32, u32, *mut VideoMemoryInfo) -> i32;

    pub struct Gpu {
        module: *mut c_void,
        factory: *mut c_void,
        adapter3: *mut c_void,
        query: QueryVideoMemoryInfo,
    }

    impl Gpu {
        fn new() -> Result<Self, String> {
            unsafe {
                let module = LoadLibraryA(c"dxgi.dll".as_ptr());
                if module.is_null() {
                    return Err("dxgi.dll is unavailable in this session".to_string());
                }
                let create_ptr = GetProcAddress(module, c"CreateDXGIFactory1".as_ptr());
                if create_ptr.is_null() {
                    return Err("CreateDXGIFactory1 is unavailable".to_string());
                }
                let create: CreateFactory = std::mem::transmute(create_ptr);
                let mut factory: *mut c_void = std::ptr::null_mut();
                let hr = create(&IID_IDXGIFACTORY1, &mut factory);
                if hr < 0 || factory.is_null() {
                    return Err(format!("CreateDXGIFactory1 failed, HRESULT 0x{:08x}", hr as u32));
                }
                let fvtbl = *(factory as *const *const Vtbl13);
                let enum_adapters: EnumAdapters1 = std::mem::transmute((*fvtbl).q12);
                let release: Release = std::mem::transmute((*fvtbl).q2);
                let mut adapter1: *mut c_void = std::ptr::null_mut();
                let hr = enum_adapters(factory, 0, &mut adapter1);
                if hr < 0 || adapter1.is_null() {
                    release(factory);
                    return Err(format!("EnumAdapters1 failed, HRESULT 0x{:08x}", hr as u32));
                }
                let avtbl = *(adapter1 as *const *const Vtbl13);
                let qi: QueryInterface = std::mem::transmute((*avtbl).q0);
                let rel1: Release = std::mem::transmute((*avtbl).q2);
                let mut adapter3: *mut c_void = std::ptr::null_mut();
                let hr = qi(adapter1, &IID_IDXGIADAPTER3, &mut adapter3);
                rel1(adapter1);
                if hr < 0 || adapter3.is_null() {
                    release(factory);
                    return Err(format!("IDXGIAdapter3 QueryInterface failed, HRESULT 0x{:08x}", hr as u32));
                }
                let q3vtbl = *(adapter3 as *const *const Vtbl13);
                let query: QueryVideoMemoryInfo = std::mem::transmute((*q3vtbl).q12);
                Ok(Gpu {
                    module,
                    factory,
                    adapter3,
                    query,
                })
            }
        }

        fn sample(&self) -> Result<GpuSample, String> {
            let mut info = VideoMemoryInfo::default();
            let hr = unsafe { (self.query)(self.adapter3, 0, 0, &mut info) };
            if hr < 0 {
                return Err(format!("QueryVideoMemoryInfo failed, HRESULT 0x{:08x}", hr as u32));
            }
            Ok(GpuSample {
                budget: info.budget,
                current_usage: info.current_usage,
            })
        }
    }

    impl Drop for Gpu {
        fn drop(&mut self) {
            unsafe {
                let vtbl3 = *(self.adapter3 as *const *const Vtbl13);
                let rel3: Release = std::mem::transmute((*vtbl3).q2);
                rel3(self.adapter3);
                let fvtbl = *(self.factory as *const *const Vtbl13);
                let relf: Release = std::mem::transmute((*fvtbl).q2);
                relf(self.factory);
                FreeLibrary(self.module);
            }
        }
    }
}

#[cfg(target_os = "linux")]
mod other {
    use super::{descendants, GpuSample, MemSample, TreeSample};
    use std::cell::RefCell;
    use std::fs;
    use std::time::{Duration, Instant};

    /// The process list changes slower than the 10 ms sample cadence. One
    /// enumeration per 100 ms keeps the sample interval inside the guide target.
    const ROWS_TTL: Duration = Duration::from_millis(100);

    /// Linux mapping onto the Windows-shaped `MemSample`:
    ///   working_set      <- smaps_rollup Rss, else status VmRSS
    ///   peak_working_set <- status VmHWM (the kernel RSS high-water mark)
    ///   pagefile         <- smaps_rollup Swap, else status VmSwap (Linux has no
    ///                       pagefile-charge counter; swap is the closest field)
    ///   peak_pagefile    <- current swap, because the kernel exposes no
    ///                       peak-swap counter
    ///   private          <- smaps_rollup Private_Clean + Private_Dirty, else VmData
    pub struct Sampler {
        pid: u32,
        gpu: bool,
        tree: bool,
        rows: RefCell<Option<(Instant, Vec<(u32, u32)>)>>,
    }

    impl Sampler {
        pub fn new(pid: u32, with_gpu: bool, with_tree: bool) -> Result<Self, String> {
            let pid = if pid == 0 { std::process::id() } else { pid };
            let status = format!("/proc/{pid}/status");
            if !std::path::Path::new(&status).exists() {
                return Err(format!("{status} is unavailable for pid {pid}"));
            }
            Ok(Sampler {
                pid,
                gpu: with_gpu,
                tree: with_tree,
                rows: RefCell::new(None),
            })
        }

        pub fn memory(&self) -> Result<MemSample, String> {
            read_memory(self.pid)
        }

        pub fn gpu(&self) -> Result<GpuSample, String> {
            if !self.gpu {
                return Err("GPU query not requested (pass --gpu)".to_string());
            }
            drm_gpu(self.pid)
        }

        pub fn tree(&self) -> Result<TreeSample, String> {
            if !self.tree {
                return Err("process tree sampling not requested (pass --tree)".to_string());
            }
            let rows = {
                let mut cache = self.rows.borrow_mut();
                let stale = match cache.as_ref() {
                    Some((at, _)) => at.elapsed() >= ROWS_TTL,
                    None => true,
                };
                if stale {
                    *cache = Some((Instant::now(), process_rows()?));
                }
                cache.as_ref().map(|(_, r)| r.clone()).unwrap_or_default()
            };
            let mut t = TreeSample {
                process_count: 0,
                skipped: 0,
                working_set_sum: 0,
                peak_working_set_sum: 0,
                peak_pagefile_sum: 0,
                max_process_peak_working_set: 0,
            };
            for pid in descendants(&rows, self.pid) {
                match read_memory(pid) {
                    Ok(m) => {
                        t.process_count += 1;
                        t.working_set_sum += m.working_set;
                        t.peak_working_set_sum += m.peak_working_set;
                        t.peak_pagefile_sum += m.peak_pagefile;
                        t.max_process_peak_working_set = t.max_process_peak_working_set.max(m.peak_working_set);
                    }
                    Err(_) => t.skipped += 1,
                }
            }
            Ok(t)
        }
    }

    fn read_memory(pid: u32) -> Result<MemSample, String> {
        let status_path = format!("/proc/{pid}/status");
        let status = fs::read_to_string(&status_path).map_err(|e| format!("cannot read {status_path}: {e}"))?;
        let rollup = fs::read_to_string(format!("/proc/{pid}/smaps_rollup"))
            .ok()
            .map(|s| parse_smaps_rollup(&s));

        let working_set = rollup
            .as_ref()
            .and_then(|r| r.rss)
            .or_else(|| proc_kib(&status, "VmRSS"))
            .ok_or_else(|| format!("{status_path} has no VmRSS"))?;
        let private = rollup
            .as_ref()
            .map(|r| r.private_clean + r.private_dirty)
            .or_else(|| proc_kib(&status, "VmData"))
            .unwrap_or(0);
        let swap = rollup
            .as_ref()
            .and_then(|r| r.swap)
            .or_else(|| proc_kib(&status, "VmSwap"))
            .unwrap_or(0);
        let peak = proc_kib(&status, "VmHWM").unwrap_or(working_set);

        Ok(MemSample {
            working_set,
            peak_working_set: peak,
            pagefile: swap,
            peak_pagefile: swap,
            private,
        })
    }

    /// Every `(pid, ppid)` pair visible in `/proc`. Processes that exit or
    /// deny access between the directory read and the status read are skipped.
    fn process_rows() -> Result<Vec<(u32, u32)>, String> {
        let dir = fs::read_dir("/proc").map_err(|e| format!("cannot read /proc: {e}"))?;
        let mut rows = Vec::new();
        for entry in dir {
            let Ok(entry) = entry else { continue };
            let Some(pid) = entry.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else {
                continue;
            };
            let Ok(status) = fs::read_to_string(format!("/proc/{pid}/status")) else {
                continue;
            };
            if let Some(ppid) = proc_u32(&status, "PPid") {
                rows.push((pid, ppid));
            }
        }
        Ok(rows)
    }

    /// Read one numeric `/proc/<pid>/status` field. Memory fields carry a
    /// `kB` unit and are converted to bytes.
    fn proc_kib(text: &str, key: &str) -> Option<u64> {
        text.lines().find_map(|line| {
            let (k, rest) = line.split_once(':')?;
            if k.trim() != key {
                return None;
            }
            let mut it = rest.split_whitespace();
            let n = it.next()?.parse::<u64>().ok()?;
            match it.next() {
                Some("kB") | Some("KiB") => Some(n.saturating_mul(1024)),
                _ => None,
            }
        })
    }

    fn proc_u32(text: &str, key: &str) -> Option<u32> {
        text.lines().find_map(|line| {
            let (k, rest) = line.split_once(':')?;
            if k.trim() != key {
                return None;
            }
            rest.split_whitespace().next()?.parse().ok()
        })
    }

    #[derive(Default)]
    struct Rollup {
        rss: Option<u64>,
        private_clean: u64,
        private_dirty: u64,
        swap: Option<u64>,
    }

    fn parse_smaps_rollup(text: &str) -> Rollup {
        Rollup {
            rss: proc_kib(text, "Rss"),
            private_clean: proc_kib(text, "Private_Clean").unwrap_or(0),
            private_dirty: proc_kib(text, "Private_Dirty").unwrap_or(0),
            swap: proc_kib(text, "Swap"),
        }
    }

    /// DRM counters from one fdinfo file.
    #[derive(Default)]
    struct Fdinfo {
        driver: Option<String>,
        engines: u32,
        vram: Option<u64>,
        gtt: Option<u64>,
        system: Option<u64>,
        total_vram: Option<u64>,
    }

    fn parse_fdinfo(text: &str) -> Fdinfo {
        let mut f = Fdinfo::default();
        for line in text.lines() {
            let Some((k, rest)) = line.split_once(':') else {
                continue;
            };
            let k = k.trim();
            if k == "drm-driver" {
                f.driver = Some(rest.trim().to_string());
            } else if k.starts_with("drm-engine-") {
                f.engines += 1;
            } else if k == "drm-memory-vram" {
                f.vram = drm_kib(rest);
            } else if k == "drm-memory-gtt" {
                f.gtt = drm_kib(rest);
            } else if k == "drm-memory-system" {
                f.system = drm_kib(rest);
            } else if k == "drm-total-vram" {
                f.total_vram = drm_kib(rest);
            }
        }
        f
    }

    fn drm_kib(rest: &str) -> Option<u64> {
        let mut it = rest.split_whitespace();
        let n = it.next()?.parse::<u64>().ok()?;
        match it.next() {
            Some("KiB") | Some("kB") => Some(n.saturating_mul(1024)),
            _ => None,
        }
    }

    /// Sum the DRM memory counters of every fd the process holds. The budget is
    /// `drm-total-vram` when the driver reports it; 0 means the driver did not.
    fn drm_gpu(pid: u32) -> Result<GpuSample, String> {
        let dir_path = format!("/proc/{pid}/fdinfo");
        let dir = fs::read_dir(&dir_path).map_err(|e| format!("cannot read {dir_path}: {e}"))?;
        let mut usage = 0u64;
        let mut total_vram: Option<u64> = None;
        let mut saw_drm = false;
        let mut saw_memory = false;
        for entry in dir {
            let Ok(entry) = entry else { continue };
            let Ok(text) = fs::read_to_string(entry.path()) else {
                continue;
            };
            let f = parse_fdinfo(&text);
            if f.driver.is_none() && f.engines == 0 {
                continue;
            }
            saw_drm = true;
            if let Some(mem) = f.vram.or(f.gtt).or(f.system) {
                saw_memory = true;
                usage = usage.saturating_add(mem);
            }
            if let Some(total) = f.total_vram {
                total_vram = Some(total_vram.map_or(total, |t| t.max(total)));
            }
        }
        if !saw_drm {
            return Err(format!("no DRM client in {dir_path}; no drm-driver or drm-engine lines"));
        }
        if !saw_memory {
            return Err(format!("DRM fdinfo under {dir_path} has no drm-memory counters"));
        }
        Ok(GpuSample {
            budget: total_vram.unwrap_or(0),
            current_usage: usage,
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        const STATUS: &str = "\
Name:\tprobe
State:\tR (running)
PPid:\t42
VmHWM:\t   12345 kB
VmRSS:\t    9876 kB
VmData:\t    4321 kB
VmSwap:\t     123 kB
";

        const ROLLUP: &str = "\
Rss:               20480 kB
Pss:               10240 kB
Private_Clean:       512 kB
Private_Dirty:      1024 kB
Swap:                256 kB
";

        #[test]
        fn status_fields_convert_kib() {
            assert_eq!(proc_kib(STATUS, "VmHWM"), Some(12345 * 1024));
            assert_eq!(proc_kib(STATUS, "VmRSS"), Some(9876 * 1024));
            assert_eq!(proc_kib(STATUS, "VmData"), Some(4321 * 1024));
            assert_eq!(proc_kib(STATUS, "VmSwap"), Some(123 * 1024));
            assert_eq!(proc_u32(STATUS, "PPid"), Some(42));
            assert_eq!(proc_kib(STATUS, "Missing"), None);
        }

        #[test]
        fn smaps_rollup_parses_available_fields() {
            let r = parse_smaps_rollup(ROLLUP);
            assert_eq!(r.rss, Some(20480 * 1024));
            assert_eq!(r.private_clean, 512 * 1024);
            assert_eq!(r.private_dirty, 1024 * 1024);
            assert_eq!(r.swap, Some(256 * 1024));
        }

        #[test]
        fn fdinfo_parses_engines_and_memory() {
            let f = parse_fdinfo(
                "pos:\t0\n\
                 drm-driver:\ti915\n\
                 drm-pdev:\t0000:00:02.0\n\
                 drm-engine-render:\t123456789 ns\n\
                 drm-engine-copy:\t0 ns\n\
                 drm-memory-vram:\t4096 KiB\n\
                 drm-memory-gtt:\t2048 KiB\n\
                 drm-total-vram:\t8192 KiB\n",
            );
            assert_eq!(f.driver.as_deref(), Some("i915"));
            assert_eq!(f.engines, 2);
            assert_eq!(f.vram, Some(4096 * 1024));
            assert_eq!(f.gtt, Some(2048 * 1024));
            assert_eq!(f.total_vram, Some(8192 * 1024));
        }

        #[test]
        fn fdinfo_without_drm_lines_is_plain_file() {
            let f = parse_fdinfo("pos:\t0\nflags:\t0100002\n");
            assert!(f.driver.is_none());
            assert_eq!(f.engines, 0);
            assert!(f.vram.is_none());
        }
    }
}

#[cfg(all(not(windows), not(target_os = "linux")))]
mod other {
    use super::{GpuSample, MemSample, TreeSample};
    pub struct Sampler;
    impl Sampler {
        pub fn new(_pid: u32, _with_gpu: bool, _with_tree: bool) -> Result<Self, String> {
            Err("macOS sampler is not implemented; this probe supports Linux and Windows".to_string())
        }
        pub fn memory(&self) -> Result<MemSample, String> {
            unreachable!()
        }
        pub fn gpu(&self) -> Result<GpuSample, String> {
            unreachable!()
        }
        pub fn tree(&self) -> Result<TreeSample, String> {
            unreachable!()
        }
    }
}
