// Copyright (c) 2026, Prabal Patra. All rights reserved.
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! Thread states (`STATE_*` in `<sys/states.h>`), which are the thread event codes.

macro_rules! thread_states {
    ($($variant:ident = $code:literal, $name:literal;)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum ThreadState {
            $($variant,)*
            Unknown(u16),
        }

        impl ThreadState {
            pub fn from_code(code: u16) -> Self {
                match code {
                    $($code => Self::$variant,)*
                    other => Self::Unknown(other),
                }
            }

            /// The `traceprinter` label without its `TH` prefix.
            pub fn name(&self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)*
                    Self::Unknown(_) => "UNKNOWN",
                }
            }
        }
    };
}

thread_states! {
    Dead = 0, "DEAD";
    Running = 1, "RUNNING";
    Ready = 2, "READY";
    Stopped = 3, "STOPPED";
    Send = 4, "SEND";
    Receive = 5, "RECEIVE";
    Reply = 6, "REPLY";
    MqSend = 7, "MQ_SEND";
    MqReceive = 8, "MQ_RECEIVE";
    WaitPage = 9, "WAITPAGE";
    SigSuspend = 10, "SIGSUSPEND";
    SigWaitInfo = 11, "SIGWAITINFO";
    NanoSleep = 12, "NANOSLEEP";
    Mutex = 13, "MUTEX";
    Condvar = 14, "CONDVAR";
    Join = 15, "JOIN";
    Intr = 16, "INTR";
    Sem = 17, "SEM";
    WaitCtx = 18, "WAITCTX";
    RwlockRead = 19, "RWLOCK_READ";
    RwlockWrite = 20, "RWLOCK_WRITE";
    Barrier = 21, "BARRIER";
    Pipe = 22, "PIPE";
    Create = 24, "CREATE";
    Destroy = 25, "DESTROY";
    MuonMutex = 26, "MUON_MUTEX";
    TraceBuffer = 27, "TRACEBUFFER";
    IntrAttachEv = 28, "INTR_ATTACH_EV";
    TimerDelegate = 29, "TIMER_DELEGATE";
    SendNotify = 30, "SEND_NOTIFY";
}

impl ThreadState {
    /// Blocked on a mutex, semaphore, condition variable or rwlock: a wait
    /// on a sync object, whether or not the analysis can judge it.
    pub fn is_sync_object_wait(self) -> bool {
        use ThreadState::*;
        matches!(
            self,
            Mutex | MuonMutex | Sem | Condvar | RwlockRead | RwlockWrite
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_codes_both_ways() {
        assert_eq!(ThreadState::from_code(13), ThreadState::Mutex);
        assert_eq!(ThreadState::Mutex.name(), "MUTEX");
        assert_eq!(ThreadState::from_code(23), ThreadState::Unknown(23));
    }

    #[test]
    fn sync_object_waits() {
        assert!(ThreadState::Condvar.is_sync_object_wait());
        assert!(ThreadState::MuonMutex.is_sync_object_wait());
        assert!(!ThreadState::Ready.is_sync_object_wait());
        assert!(!ThreadState::Reply.is_sync_object_wait());
    }
}
