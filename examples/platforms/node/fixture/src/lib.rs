//! What the Node.js targets do beyond the shared demo: calls and wakes that come from threads of the library, and integers as wide as a pointer.

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::thread;
use std::time::Duration;

use boltffi::*;

boltffi::scaffolding!();

/// A value that a thread computes.
struct Computed<Value> {
    state: Arc<Mutex<(Option<Value>, Option<Waker>)>>,
}

impl<Value: Send + 'static> Computed<Value> {
    fn on_thread(compute: impl FnOnce() -> Value + Send + 'static) -> Self {
        let state = Arc::new(Mutex::new((None, None::<Waker>)));
        let shared = Arc::clone(&state);
        thread::spawn(move || {
            let value = compute();
            let waker = {
                let mut state = shared.lock().unwrap();
                state.0 = Some(value);
                state.1.take()
            };
            if let Some(waker) = waker {
                waker.wake();
            }
        });
        Self { state }
    }
}

impl<Value> Future for Computed<Value> {
    type Output = Value;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Value> {
        let mut state = self.state.lock().unwrap();
        match state.0.take() {
            Some(value) => Poll::Ready(value),
            None => {
                state.1 = Some(context.waker().clone());
                Poll::Pending
            }
        }
    }
}

#[error]
#[derive(Clone, Debug, PartialEq)]
pub enum JobError {
    Refused { reason: String },
}

impl From<UnexpectedFfiCallbackError> for JobError {
    fn from(error: UnexpectedFfiCallbackError) -> Self {
        Self::Refused {
            reason: error.to_string(),
        }
    }
}

#[export]
pub trait Job: Send + Sync {
    fn run(&self, value: i32) -> i32;
    fn describe(&self, subject: String) -> String;
    fn attempt(&self, value: i32) -> Result<i32, JobError>;
}

static LIVE_JOBS: AtomicUsize = AtomicUsize::new(0);

struct Counted(Arc<dyn Job>);

impl Counted {
    fn new(job: Arc<dyn Job>) -> Self {
        LIVE_JOBS.fetch_add(1, Ordering::SeqCst);
        Self(job)
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        LIVE_JOBS.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Jobs that a thread still holds.
#[export]
pub fn live_jobs() -> u32 {
    LIVE_JOBS.load(Ordering::SeqCst) as u32
}

/// Calls `job` on a thread, and drops it there.
#[export]
pub async fn run_on_thread(job: Arc<dyn Job>, value: i32) -> i32 {
    let job = Counted::new(job);
    Computed::on_thread(move || job.0.run(value)).await
}

#[export]
pub async fn describe_on_thread(job: Arc<dyn Job>, subject: String) -> String {
    let job = Counted::new(job);
    Computed::on_thread(move || job.0.describe(subject)).await
}

#[export]
pub async fn attempt_on_thread(job: Arc<dyn Job>, value: i32) -> Result<i32, JobError> {
    let job = Counted::new(job);
    Computed::on_thread(move || job.0.attempt(value)).await
}

/// Calls `job` on the calling thread.
#[export]
pub fn run_here(job: Arc<dyn Job>, value: i32) -> i32 {
    job.run(value)
}

/// Calls `closure` once from each of `threads` threads.
#[export]
pub fn call_on_threads(closure: impl Fn(u32) -> u32 + Send + Sync + 'static, threads: u32) {
    let closure = Arc::new(closure);
    (0..threads).for_each(|index| {
        let closure = Arc::clone(&closure);
        thread::spawn(move || closure(index));
    });
}

/// Answers from a thread after `milliseconds`.
#[export]
pub async fn delayed(value: String, milliseconds: u32) -> String {
    Computed::on_thread(move || {
        thread::sleep(Duration::from_millis(u64::from(milliseconds)));
        value
    })
    .await
}

/// Never answers.
#[export]
pub async fn never() -> u32 {
    std::future::pending().await
}

/// Calls `job` when it is polled for the first time, and never answers.
#[export]
pub async fn run_and_never_answer(job: Arc<dyn Job>, value: i32) -> i32 {
    job.run(value);
    std::future::pending().await
}

#[export]
pub struct Ticker {
    ticks: Arc<StreamProducer<u32>>,
}

impl Default for Ticker {
    fn default() -> Self {
        Self::new()
    }
}

#[export]
impl Ticker {
    pub fn new() -> Self {
        Self {
            ticks: Arc::new(StreamProducer::new(1024)),
        }
    }

    /// Emits the numbers below `count` from a thread.
    pub fn start(&self, count: u32) {
        let ticks = Arc::clone(&self.ticks);
        thread::spawn(move || {
            (0..count).for_each(|tick| {
                ticks.push(tick);
                thread::sleep(Duration::from_millis(1));
            });
        });
    }

    #[ffi_stream(item = u32)]
    pub fn ticks(&self) -> Arc<EventSubscription<u32>> {
        self.ticks.subscribe()
    }
}

#[data]
#[derive(Clone, Debug, PartialEq)]
pub struct Extent {
    pub label: String,
    pub size: usize,
    pub offset: isize,
    pub sizes: Vec<usize>,
    pub limit: Option<usize>,
}

#[export]
pub fn echo_extent(extent: Extent) -> Extent {
    extent
}

#[export]
pub fn echo_size(size: usize) -> usize {
    size
}

#[export]
pub fn largest_size() -> usize {
    usize::MAX
}

#[export]
pub fn find_size(sizes: Vec<usize>, wanted: usize) -> Option<usize> {
    sizes.iter().position(|size| *size == wanted)
}

#[export]
pub fn double_sizes(sizes: &mut [usize]) {
    sizes.iter_mut().for_each(|size| *size *= 2);
}

#[export]
pub fn echo_wide(value: u64) -> u64 {
    value
}

#[export]
pub fn echo_optional_wide(value: Option<i64>) -> Option<i64> {
    value
}

#[export]
pub fn echo_text(value: String) -> String {
    value
}

#[export]
pub fn echo_bytes(value: Vec<u8>) -> Vec<u8> {
    value
}

#[data]
#[derive(Clone, Debug, PartialEq)]
pub enum Rule {
    Off,
    Level(u8),
    Named { name: String, aliases: Vec<String> },
}

#[data]
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub rules: BTreeMap<String, Rule>,
    pub notes: BTreeMap<String, Option<String>>,
}

#[export]
pub fn echo_settings(settings: Settings) -> Settings {
    settings
}

/// The bindings name the variant of an enum `tag` themselves.
#[data]
#[derive(Clone, Debug, PartialEq)]
pub enum Group {
    Fixed {
        tag: Option<String>,
        members: Vec<String>,
    },
    Free(String),
}

/// JavaScript modules cannot declare a variable called `arguments` or `eval`.
#[data]
#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    pub tag: String,
    pub arguments: Vec<String>,
}

#[export]
pub fn echo_group(group: Group) -> Group {
    group
}

#[export]
pub fn echo_command(arguments: Command, eval: bool) -> Option<Command> {
    eval.then_some(arguments)
}
