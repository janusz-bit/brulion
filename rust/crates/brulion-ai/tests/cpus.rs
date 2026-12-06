//! The processor cores the model on the device computes on (`tst_ai_cpus.cpp`): read from a
//! folder laid out as Linux's /sys/devices/system/cpu, the slow cores of a phone's processor left
//! out — processors as their kernels describe them (capacities from the cores' device trees, the
//! clocks in kHz).

mod common;

use brulion_ai::cpus::{
    CpuCore, MAX_COMPUTE_THREADS, compute_cores, core_list, cpu_cores, cpu_cores_here,
};
use common::{TempDir, write};
use std::path::Path;

/// A sysfs folder in `root`: core i has `cores[i]` — "capacity/kHz[/siblings]", either of the
/// first two may be "" (no file) or not a number, the third is the list of the logical processors
/// on the same physical core (none: no such file); `online` the list of the online ones ("": no
/// such file).
fn lay_out(root: &Path, cores: &[String], online: &str) {
    std::fs::create_dir_all(root).unwrap();
    if !online.is_empty() {
        write(&root.join("online"), format!("{online}\n").as_bytes());
    }
    for (i, core) in cores.iter().enumerate() {
        let dir = root.join(format!("cpu{i}"));
        std::fs::create_dir_all(&dir).unwrap();
        let parts: Vec<&str> = core.split('/').collect();
        let part = |n: usize| parts.get(n).copied().unwrap_or("");
        if !part(0).is_empty() {
            write(
                &dir.join("cpu_capacity"),
                format!("{}\n", part(0)).as_bytes(),
            );
        }
        if !part(1).is_empty() {
            write(
                &dir.join("cpufreq/cpuinfo_max_freq"),
                format!("{}\n", part(1)).as_bytes(),
            );
        }
        if !part(2).is_empty() {
            write(
                &dir.join("topology/core_cpus_list"),
                format!("{}\n", part(2)).as_bytes(),
            );
        }
    }
    // Other entries of the folder that are no cores.
    std::fs::create_dir_all(root.join("cpufreq")).unwrap();
    std::fs::create_dir_all(root.join("cpuidle")).unwrap();
    write(&root.join("possible"), b"0-15\n");
}

fn times(n: usize, core: &str) -> Vec<String> {
    vec![core.to_string(); n]
}

fn cat(parts: Vec<Vec<String>>) -> Vec<String> {
    parts.into_iter().flatten().collect()
}

fn one(core: &str) -> Vec<String> {
    vec![core.to_string()]
}

#[test]
fn compute_cores_rows() {
    let mut raptor_lake: Vec<String> = Vec::new();
    for i in 0..12 {
        raptor_lake.push(format!("1024/4600000/{}-{}", i & !1, i | 1));
    }
    for i in 12..16 {
        raptor_lake.push(format!("1024/3400000/{i}"));
    }
    let mut ryzen: Vec<String> = Vec::new();
    for i in 0..16 {
        ryzen.push(format!("1024/5100000/{},{}", i % 8, i % 8 + 8));
    }
    #[rustfmt::skip]
    let rows: Vec<(&str, Vec<String>, &str, Vec<i32>)> = vec![
        // Phones: the slow cluster (Cortex-A5xx) is left out, fast cores of two kinds stay.
        ("Pixel 9 Pro (Tensor G4: 4 × A520, 3 × A720, X4)",
         cat(vec![times(4, "250/1950000"), times(3, "620/2600000"), one("1024/3105000")]),
         "0-7", vec![4, 5, 6, 7]),
        ("Snapdragon 8 Gen 3 (2 × A520, 5 × A720, X4)",
         cat(vec![times(2, "380/2265600"), times(3, "900/3148800"), times(2, "860/2956800"), one("1024/3302400")]),
         "0-7", vec![2, 3, 4, 5, 6, 7]),
        ("Helio G99 (6 × A55, 2 × A76): two threads, not four",
         cat(vec![times(6, "400/2000000"), times(2, "1024/2200000")]), "0-7", vec![6, 7]),
        ("Exynos 2400 (10 cores: 4 × A520, 5 × A720, X4)",
         cat(vec![times(4, "280/1960000"), times(3, "640/2600000"), times(2, "720/2900000"), one("1024/3210000")]),
         "0-9", vec![4, 5, 6, 7, 8, 9]),
        // No slow cores: every core computes.
        ("Snapdragon 8 Elite (6 + 2 Oryon)",
         cat(vec![times(6, "830/3532800"), times(2, "1024/4320000")]), "0-7", vec![0, 1, 2, 3, 4, 5, 6, 7]),
        ("Dimensity 9300 (4 × A720, 4 × X4)",
         cat(vec![times(4, "700/2000000"), times(3, "960/2850000"), one("1024/3250000")]),
         "0-7", vec![0, 1, 2, 3, 4, 5, 6, 7]),
        ("Raspberry Pi 4 (4 × A72)", times(4, "1024/1800000"), "0-3", vec![0, 1, 2, 3]),
        ("no clocks either", times(4, "1024/"), "0-3", vec![0, 1, 2, 3]),
        // A kernel that does not know the cores' capacities says 1024 for each: their clocks tell.
        ("every capacity 1024, the clocks of a Tensor G4",
         cat(vec![times(4, "1024/1950000"), times(3, "1024/2600000"), one("1024/3105000")]),
         "0-7", vec![4, 5, 6, 7]),
        ("every capacity 1024, the clocks of a Snapdragon 8 Elite",
         cat(vec![times(6, "1024/3532800"), times(2, "1024/4320000")]), "0-7", vec![0, 1, 2, 3, 4, 5, 6, 7]),
        ("every capacity 1024, clocks a little apart",
         cat(vec![times(4, "1024/2000000"), times(4, "1024/2200000")]), "0-7", vec![0, 1, 2, 3, 4, 5, 6, 7]),
        // A PC's processor (a kernel that has capacities: 1024 each): one thread per physical
        // core, not on its SMT sibling, no efficiency cores (their clocks tell).
        ("i5-13450HX (6 P-cores with SMT, 4 E-cores)", raptor_lake, "0-15", vec![0, 2, 4, 6, 8, 10]),
        ("Ryzen 7 (8 cores, siblings 8 apart)", ryzen, "0-15", vec![0, 1, 2, 3, 4, 5, 6, 7]),
        ("a sibling offline: the other one computes",
         vec!["1024/4000000/0-1".into(), "1024/4000000/0-1".into(), "1024/4000000/2-3".into(), "1024/4000000/2-3".into()],
         "1-3", vec![1, 2]),
        ("a sibling list that is none: each its own core", times(4, "1024/4000000/two"), "0-3", vec![0, 1, 2, 3]),
        // At most eight, the fastest.
        ("a 16-core server", times(16, "1024/3000000"), "0-15", vec![0, 1, 2, 3, 4, 5, 6, 7]),
        ("12 cores, 4 slow",
         cat(vec![times(4, "300/2000000"), times(4, "900/2800000"), times(4, "1024/3200000")]),
         "0-11", vec![4, 5, 6, 7, 8, 9, 10, 11]),
        // Only the online cores.
        ("two fast cores offline",
         cat(vec![times(4, "250/1950000"), times(3, "620/2600000"), one("1024/3105000")]), "0-4,7", vec![4, 7]),
        ("no list of the online cores: the cores' folders",
         cat(vec![times(2, "400/2000000"), times(2, "1024/2400000")]), "", vec![2, 3]),
        ("a list that is none: the cores' folders",
         cat(vec![times(2, "400/2000000"), times(2, "1024/2400000")]), "zero to three", vec![2, 3]),
        // A one-core gap is no cluster of fast cores: all of them.
        ("one fast core", cat(vec![times(3, "400/1800000"), one("1024/2800000")]), "0-3", vec![0, 1, 2, 3]),
        // Not told how fast the cores are (a PC with an older kernel: SMT siblings, efficiency
        // cores unknown): none chosen — the runner's own rule.
        ("a PC's processor (no capacities)", times(16, "/4600000"), "0-15", vec![]),
        ("one core without its capacity", cat(vec![times(3, "1024/2000000"), one("/2000000")]), "0-3", vec![]),
        ("a capacity that is no number", cat(vec![times(3, "1024/2000000"), one("fast/2000000")]), "0-3", vec![]),
        ("no cores", vec![], "", vec![]),
    ];
    for (n, (name, cores, online, expected)) in rows.into_iter().enumerate() {
        let dir = TempDir::new(&format!("cpus{n}"));
        let root = dir.join("devices/system/cpu");
        lay_out(&root, &cores, online);
        assert_eq!(compute_cores(&cpu_cores(&root)), expected, "{name}");
    }
}

#[test]
fn reads_the_cores() {
    let dir = TempDir::new("cpus-read");
    let root = dir.join("cpu");
    lay_out(
        &root,
        &[
            "250/1950000".into(),
            " 620 /2600000".into(),
            "1024/".into(),
            "/3105000".into(),
        ],
        "0-3",
    );
    let cores = cpu_cores(&root);
    assert_eq!(cores.len(), 4);
    assert_eq!(cores[0], CpuCore::new(0, 250, 1_950_000));
    assert_eq!(cores[1], CpuCore::new(1, 620, 2_600_000));
    assert_eq!(cores[2], CpuCore::new(2, 1024, 0));
    assert_eq!(cores[3], CpuCore::new(3, 0, 3_105_000));
    // The cores sharing one physical core: by the list's newer name or its older one.
    write(&root.join("cpu0/topology/core_cpus_list"), b"0-1\n");
    write(&root.join("cpu1/topology/thread_siblings_list"), b"0-1\n");
    write(&root.join("cpu2/topology/core_cpus_list"), b"2\n");
    write(&root.join("cpu3/topology/core_cpus_list"), b"0-1\n"); // not its own: not told
    assert_eq!(cpu_cores(&root)[0].first_sibling, 0);
    assert_eq!(cpu_cores(&root)[1].first_sibling, 0);
    assert_eq!(cpu_cores(&root)[2].first_sibling, 2);
    assert_eq!(cpu_cores(&root)[3].first_sibling, -1);

    // No such folder (Windows, macOS, the browser): no cores.
    assert!(cpu_cores(&dir.join("nonexistent")).is_empty());
    // A list of online cores that names a core without a folder: one known by its number only.
    write(&root.join("online"), b"0-4\n");
    assert_eq!(cpu_cores(&root).len(), 5);
    assert_eq!(cpu_cores(&root).last(), Some(&CpuCore::new(4, 0, 0)));

    // This machine's own: whatever it says, the cores chosen are among its online ones.
    let here = cpu_cores_here();
    let chosen = compute_cores(&here);
    assert!(chosen.len() <= MAX_COMPUTE_THREADS);
    for core in chosen {
        assert!(here.iter().any(|c| c.index == core));
    }
}

#[test]
fn core_list_rows() {
    assert_eq!(core_list(&[]), "");
    assert_eq!(core_list(&[3]), "3");
    assert_eq!(core_list(&[4, 5, 6, 7]), "4-7");
    assert_eq!(core_list(&[0, 2, 4, 5]), "0,2,4-5");
    assert_eq!(core_list(&[0, 1, 3, 4, 5, 9]), "0-1,3-5,9");
}
