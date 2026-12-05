//! Synchronisation objects: mutexes, lightweight mutexes and conditions, and event flags. Error codes are the
//! public `SCE_KERNEL_ERROR_*` values of the vitasdk headers; behaviour is the documented one plus what the game is
//! observed to need. Callbacks (the `CB` variants) are not modelled: they behave like their plain forms.

use crate::sched::{CondWait, State, Wait};
use crate::{Error, Kernel, Res};
use loader::Memory;
use std::collections::VecDeque;

pub const ERR_WAIT_TIMEOUT: u32 = 0x8002_8005;
pub const ERR_UNKNOWN_THREAD_ID: u32 = 0x8002_8021;
pub const ERR_NOT_DORMANT: u32 = 0x8002_8028;
pub const ERR_UNKNOWN_EVF_ID: u32 = 0x8002_80e1;
pub const ERR_EVF_COND: u32 = 0x8002_80e3;
pub const ERR_UNKNOWN_LW_COND_ID: u32 = 0x8002_81c1;
pub const ERR_WAIT_DELETE_LW_COND: u32 = 0x8002_81c3;

/// The two kinds of mutex share one implementation: a lightweight mutex is named by the address of its work area
/// in guest memory, a normal one by a uid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MutexKind {
    Lw,
    Normal,
}

impl MutexKind {
    fn wait(self, key: u32) -> Wait {
        match self {
            MutexKind::Lw => Wait::LwMutex(key),
            MutexKind::Normal => Wait::Mutex(key),
        }
    }
    fn unknown(self) -> u32 {
        match self {
            MutexKind::Lw => 0x8002_8181,
            MutexKind::Normal => 0x8002_8141,
        }
    }
    fn underflow(self) -> u32 {
        match self {
            MutexKind::Lw => 0x8002_8184,
            MutexKind::Normal => 0x8002_8144,
        }
    }
    fn failed_to_own(self) -> u32 {
        match self {
            MutexKind::Lw => 0x8002_8185,
            MutexKind::Normal => 0x8002_8145,
        }
    }
    fn not_owned(self) -> u32 {
        match self {
            MutexKind::Lw => 0x8002_8186,
            MutexKind::Normal => 0x8002_8146,
        }
    }
}

/// A mutex that can be locked again by its owner (the lock count says how often).
#[derive(Debug, Default)]
pub(crate) struct MutexState {
    pub owner: Option<u32>,
    pub count: u32,
}

#[derive(Debug)]
pub(crate) struct EventFlag {
    pub bits: u32,
}

#[derive(Debug)]
pub(crate) struct LwCond {
    /// Work area of the lightweight mutex the condition is used with.
    pub mutex: u32,
    /// Threads waiting, oldest first.
    pub waiters: VecDeque<u32>,
}

/// Wait-mode bits of the event flag calls. The public headers name the type but not the values; these are the
/// values every console of the family is observed to use (bit 0: any bit satisfies, else all bits are needed).
const EVF_OR: u32 = 0x01;
/// After a successful wait: clear every bit, or only the awaited bits.
const EVF_CLEAR_ALL: u32 = 0x20;
const EVF_CLEAR_PAT: u32 = 0x40;

impl Kernel {
    fn mutex_table(&mut self, kind: MutexKind) -> &mut std::collections::HashMap<u32, MutexState> {
        match kind {
            MutexKind::Lw => &mut self.lw_mutexes,
            MutexKind::Normal => &mut self.mutexes,
        }
    }

    pub(crate) fn mutex_create(&mut self, kind: MutexKind, key: u32, initial: u32) -> Res {
        let owner = (initial > 0).then(|| self.cur_uid());
        let state = MutexState {
            owner,
            count: initial,
        };
        self.mutex_table(kind).insert(key, state);
        Res::Ret(0)
    }

    pub(crate) fn mutex_delete(&mut self, kind: MutexKind, key: u32) -> Res {
        if self.mutex_table(kind).remove(&key).is_none() {
            return Res::Ret(kind.unknown());
        }
        self.wake_all(kind.wait(key)); // the waiters run again and find it gone
        Res::Ret(0)
    }

    pub(crate) fn mutex_lock(
        &mut self,
        kind: MutexKind,
        key: u32,
        n: u32,
        timeout: Option<u64>,
        try_only: bool,
    ) -> Res {
        if !try_only && self.take_timeout() {
            return Res::Ret(ERR_WAIT_TIMEOUT);
        }
        let me = self.cur_uid();
        let Some(m) = self.mutex_table(kind).get_mut(&key) else {
            return Res::Ret(kind.unknown());
        };
        match m.owner {
            None => {
                m.owner = Some(me);
                m.count = n;
                Res::Ret(0)
            }
            Some(owner) if owner == me => {
                m.count = m.count.saturating_add(n);
                Res::Ret(0)
            }
            Some(_) if try_only => Res::Ret(kind.failed_to_own()),
            Some(_) => Res::Block(kind.wait(key), timeout),
        }
    }

    pub(crate) fn mutex_unlock(&mut self, kind: MutexKind, key: u32, n: u32) -> Res {
        let me = self.cur_uid();
        let Some(m) = self.mutex_table(kind).get_mut(&key) else {
            return Res::Ret(kind.unknown());
        };
        if m.owner != Some(me) {
            return Res::Ret(kind.not_owned());
        }
        if m.count < n {
            return Res::Ret(kind.underflow());
        }
        m.count -= n;
        if m.count == 0 {
            m.owner = None;
            self.wake_all(kind.wait(key));
        }
        Res::Ret(0)
    }

    pub(crate) fn evf_create(&mut self, bits: u32) -> Res {
        let uid = self.new_uid();
        self.event_flags.insert(uid, EventFlag { bits });
        Res::Ret(uid)
    }

    pub(crate) fn evf_delete(&mut self, uid: u32) -> Res {
        if self.event_flags.remove(&uid).is_none() {
            return Res::Ret(ERR_UNKNOWN_EVF_ID);
        }
        self.wake_all(Wait::EventFlag(uid));
        Res::Ret(0)
    }

    pub(crate) fn evf_set(&mut self, uid: u32, bits: u32) -> Res {
        let Some(flag) = self.event_flags.get_mut(&uid) else {
            return Res::Ret(ERR_UNKNOWN_EVF_ID);
        };
        flag.bits |= bits;
        self.wake_all(Wait::EventFlag(uid));
        Res::Ret(0)
    }

    /// `sceKernelClearEventFlag`: the pattern is ANDed with `bits` (the call's argument is the mask to keep).
    pub(crate) fn evf_clear(&mut self, uid: u32, bits: u32) -> Res {
        let Some(flag) = self.event_flags.get_mut(&uid) else {
            return Res::Ret(ERR_UNKNOWN_EVF_ID);
        };
        flag.bits &= bits;
        Res::Ret(0)
    }

    /// Waits for (or, when `poll`, tests for) the pattern `bits`; `out` receives the pattern as it was.
    pub(crate) fn evf_wait(
        &mut self,
        uid: u32,
        (bits, mode, out): (u32, u32, u32),
        timeout: Option<u64>,
        poll: bool,
        memory: &mut Memory,
    ) -> Result<Res, Error> {
        if !poll && self.take_timeout() {
            return Ok(Res::Ret(ERR_WAIT_TIMEOUT));
        }
        let Some(flag) = self.event_flags.get_mut(&uid) else {
            return Ok(Res::Ret(ERR_UNKNOWN_EVF_ID));
        };
        let satisfied = if mode & EVF_OR != 0 {
            flag.bits & bits != 0
        } else {
            flag.bits & bits == bits
        };
        if !satisfied {
            return Ok(if poll {
                Res::Ret(ERR_EVF_COND)
            } else {
                Res::Block(Wait::EventFlag(uid), timeout)
            });
        }
        let seen = flag.bits;
        // The output is written first, so a bad pointer leaves the flag as it was.
        if out != 0 {
            memory.write_u32(out, seen).map_err(Error::Memory)?;
        }
        if mode & EVF_CLEAR_ALL != 0 {
            flag.bits = 0;
        } else if mode & EVF_CLEAR_PAT != 0 {
            flag.bits &= !bits;
        }
        Ok(Res::Ret(0))
    }

    pub(crate) fn lw_cond_create(&mut self, work: u32, mutex: u32) -> Res {
        self.lw_conds.insert(
            work,
            LwCond {
                mutex,
                waiters: VecDeque::new(),
            },
        );
        Res::Ret(0)
    }

    pub(crate) fn lw_cond_delete(&mut self, work: u32) -> Res {
        let Some(cond) = self.lw_conds.remove(&work) else {
            return Res::Ret(ERR_UNKNOWN_LW_COND_ID);
        };
        // The waiters wake, take their mutex again, and only then learn the condition is gone.
        for uid in cond.waiters {
            if let Some(i) = self.thread_index(uid) {
                if let Some(wait) = &mut self.threads[i].cond {
                    wait.deleted = true;
                }
                self.wake_thread(i);
            }
        }
        Res::Ret(0)
    }

    /// `sceKernelWaitLwCond`: releases the mutex, waits for a signal, takes the mutex again. The call runs again
    /// each time the thread wakes, and `cond` on the thread says which part is done.
    pub(crate) fn lw_cond_wait(&mut self, work: u32, timeout: Option<u64>) -> Res {
        let me = self.cur_uid();
        if let Some(mut wait) = self.cur().cond {
            wait.timed_out |= self.take_timeout();
            if !wait.signaled && !wait.timed_out && !wait.deleted {
                self.cur().cond = Some(wait);
                return Res::Block(Wait::LwCond(work), None); // woken by something else: keep waiting
            }
            if wait.timed_out {
                if let Some(cond) = self.lw_conds.get_mut(&work) {
                    cond.waiters.retain(|&u| u != me);
                }
            }
            let Some(m) = self.lw_mutexes.get(&wait.mutex) else {
                self.cur().cond = None;
                return Res::Ret(MutexKind::Lw.unknown()); // the mutex was deleted meanwhile
            };
            if m.owner.is_some() {
                // Keep the outcome, drop the deadline: an expired one would put this thread ahead of the owner
                // again and again.
                self.cur().cond = Some(wait);
                self.cur().deadline = None;
                return Res::Block(Wait::LwMutex(wait.mutex), None);
            }
            self.lw_mutexes.insert(
                wait.mutex,
                MutexState {
                    owner: Some(me),
                    count: wait.count,
                },
            );
            self.cur().cond = None;
            return Res::Ret(if wait.timed_out {
                ERR_WAIT_TIMEOUT
            } else if wait.deleted {
                ERR_WAIT_DELETE_LW_COND
            } else {
                0
            });
        }
        let Some(mutex) = self.lw_conds.get(&work).map(|c| c.mutex) else {
            return Res::Ret(ERR_UNKNOWN_LW_COND_ID);
        };
        let Some(m) = self.lw_mutexes.get_mut(&mutex) else {
            return Res::Ret(MutexKind::Lw.unknown());
        };
        if m.owner != Some(me) {
            return Res::Ret(MutexKind::Lw.not_owned());
        }
        let count = m.count;
        *m = MutexState::default();
        self.wake_all(Wait::LwMutex(mutex));
        if let Some(cond) = self.lw_conds.get_mut(&work) {
            cond.waiters.push_back(me);
        }
        self.cur().cond = Some(CondWait {
            mutex,
            count,
            signaled: false,
            timed_out: false,
            deleted: false,
        });
        Res::Block(Wait::LwCond(work), timeout)
    }

    /// Signals one waiter (or all of them) of a lightweight condition.
    pub(crate) fn lw_cond_signal(&mut self, work: u32, all: bool) -> Res {
        let Some(cond) = self.lw_conds.get_mut(&work) else {
            return Res::Ret(ERR_UNKNOWN_LW_COND_ID);
        };
        // A waiter whose deadline already passed is no longer waiting (it only has to rerun its call to find out):
        // a signal is not spent on it.
        let threads = &self.threads;
        let waiting = |uid: u32| {
            threads
                .iter()
                .any(|t| t.uid == uid && t.state == State::Waiting(Wait::LwCond(work)))
        };
        let woken: Vec<u32> = if all {
            cond.waiters
                .iter()
                .copied()
                .filter(|&u| waiting(u))
                .collect()
        } else {
            cond.waiters
                .iter()
                .copied()
                .find(|&u| waiting(u))
                .into_iter()
                .collect()
        };
        cond.waiters.retain(|u| !woken.contains(u));
        for uid in woken {
            if let Some(i) = self.thread_index(uid) {
                if let Some(wait) = &mut self.threads[i].cond {
                    wait.signaled = true;
                }
                if self.threads[i].state == State::Waiting(Wait::LwCond(work)) {
                    self.wake_thread(i);
                }
            }
        }
        Res::Ret(0)
    }
}
