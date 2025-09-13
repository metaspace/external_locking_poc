use anyhow::anyhow;
use anyhow::Result;
use external_locking::ds::*;
use external_locking::lock::Lock;
use external_locking::lock::LockedBy;
use clap::Parser;
use clap::Subcommand;
use std::sync::Arc;

const ITERATIONS: u64 = 2_000_000;
const ITERATIONS_WORK: u64 = 500_000;
const THREADS: u64 = 16;

struct ExternalMultiDs {
    ds1: DataStructure<ExternalLock>,
    ds2: DataStructure<ExternalLock>,
}

impl ExternalMultiDs {
    fn new(owner: &Lock<()>) -> Self {
        Self {
            ds1: DataStructure::new_with_owner(owner),
            ds2: DataStructure::new_with_owner(owner),
        }
    }
}

struct InternalMultiDs {
    ds1: DataStructure<InternalLock>,
    ds2: DataStructure<InternalLock>,
}

impl InternalMultiDs {
    fn new() -> Self {
        Self {
            ds1: DataStructure::new(),
            ds2: DataStructure::new(),
        }
    }
}

#[derive(Copy, Clone, Subcommand)]
enum Benchmark {
    Internal,
    External,
    Both,
}

#[derive(Parser)]
struct Args {
    #[clap(long)]
    do_work: bool,
    #[clap(subcommand)]
    benchmark: Benchmark,
}

fn main() -> Result<()> {
    let args = Args::parse();
    match args.benchmark {
        Benchmark::Internal => internal(args.do_work),
        Benchmark::External => external(args.do_work),
        Benchmark::Both => both(args.do_work),
    }?;

    Ok(())
}

fn internal(do_work: bool) -> Result<()> {
    let ds = Arc::new(InternalMultiDs::new());
    let mut handles = Vec::new();
    for i in 0..THREADS {
        let handle = ds.clone();
        let handle = std::thread::spawn(move || {
            println!("Thread {i} running");
            internal_bench(do_work, handle);
        });
        handles.push(handle);
    }

    for handle in handles {
        handle.join().map_err(|_| anyhow!("Failed to join"))?;
    }

    Ok(())
}

fn internal_bench(do_work: bool, ds: Arc<InternalMultiDs>) {
    let iterations = if do_work { ITERATIONS_WORK } else { ITERATIONS };
    for _ in 0..iterations {
        let mut guard = ds.ds1.lock();
        let mut guard2 = ds.ds2.lock();
        guard.some_mut_fn(1);
        guard2.some_mut_fn(*guard.some_ref_fn());
        if do_work {
            for _ in 0..100 {
                std::hint::spin_loop();
            }
        }
    }
}

fn external(do_work: bool) -> Result<()> {
    let lock = Arc::new(Lock::new(()));
    let ds = Arc::new(LockedBy::new(&lock, ExternalMultiDs::new(&lock)));
    let mut handles = Vec::new();
    for i in 0..THREADS {
        let handle = ds.clone();
        let lock = lock.clone();
        let handle = std::thread::spawn(move || {
            println!("Thread {i} running");
            external_bench(do_work, lock, handle);
        });
        handles.push(handle);
    }

    for handle in handles {
        handle.join().map_err(|_| anyhow!("Failed to join"))?;
    }

    Ok(())
}

fn external_bench(do_work: bool, lock: Arc<Lock<()>>, ds: Arc<LockedBy<ExternalMultiDs, ()>>) {
    let iterations = if do_work { ITERATIONS_WORK } else { ITERATIONS };
    for _ in 0..iterations {
        let mut guard = lock.lock();
        ds.access_with_unlock(&mut guard, |ds, unlock| {
            let mut guard = ds.ds1.access(unlock.clone());
            let mut guard2 = ds.ds2.access(unlock);
            guard.some_mut_fn(1);
            guard2.some_mut_fn(*guard.some_ref_fn());
            if do_work {
                for _ in 0..100 {
                    std::hint::spin_loop();
                }
            }
        });
    }
}

fn both(do_work: bool) -> Result<()> {
    let ds = Arc::new(Lock::new(InternalMultiDs::new()));
    let mut handles = Vec::new();
    for i in 0..THREADS {
        let handle = ds.clone();
        let handle = std::thread::spawn(move || {
            println!("Thread {i} running");
            both_bench(do_work, handle);
        });
        handles.push(handle);
    }

    for handle in handles {
        handle.join().map_err(|_| anyhow!("Failed to join"))?;
    }

    Ok(())
}

fn both_bench(do_work: bool, ds: Arc<Lock<InternalMultiDs>>) {
    let iterations = if do_work { ITERATIONS_WORK } else { ITERATIONS };
    for _ in 0..iterations {
        let ds = ds.lock();
        let mut guard = ds.ds1.lock();
        let mut guard2 = ds.ds2.lock();
        guard.some_mut_fn(1);
        guard2.some_mut_fn(*guard.some_ref_fn());
        if do_work {
            for _ in 0..100 {
                std::hint::spin_loop();
            }
        }
    }
}
