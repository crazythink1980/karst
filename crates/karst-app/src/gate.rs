//! 启动 gate：后台启动任务（索引重建/对账/journal 回放）完成前，读写路径等待。

use std::sync::{Condvar, Mutex};

pub(crate) struct StartupGate {
    state: Mutex<StartupState>,
    cv: Condvar,
}

struct StartupState {
    ready: bool,
    error: Option<String>,
}

impl StartupGate {
    pub(crate) fn new() -> Self {
        Self {
            state: Mutex::new(StartupState {
                ready: false,
                error: None,
            }),
            cv: Condvar::new(),
        }
    }

    pub(crate) fn finish(&self, result: Result<(), String>) {
        let mut state = self.state.lock().expect("startup gate 锁可用");
        state.ready = true;
        state.error = result.err();
        self.cv.notify_all();
    }

    pub(crate) fn wait(&self) -> Result<(), String> {
        let mut state = self.state.lock().expect("startup gate 锁可用");
        while !state.ready {
            state = self.cv.wait(state).expect("startup gate 等待失败");
        }
        match &state.error {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }
}
