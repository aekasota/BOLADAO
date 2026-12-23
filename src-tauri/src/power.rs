//! A desktop-only, volatile authorization. No timer is allowed to fire without a live,
//! visible client reporting the current queue and polling the final second.
use crate::{ipc::AppState, job::JobState};
use parking_lot::Mutex;
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager, State};
use uuid::Uuid;

const MOCK: bool = cfg!(any(debug_assertions, test, feature = "local-preview"));
struct Plan {
    id: Uuid,
    sleep: bool,
    known: HashSet<Uuid>,
    jobs: HashSet<Uuid>,
    touched: Instant,
    countdown: Option<Instant>,
    /// The last heartbeat asked to wait: the window may be hidden.
    held: bool,
}
#[derive(Default)]
pub struct Controller(Mutex<Option<Plan>>);

fn tray(app: &AppHandle, active: bool) {
    if let Some(items) = app.try_state::<crate::TrayItems>() {
        for m in &items.0 {
            if m.id().as_ref() == "power_cancel" {
                let _ = m.set_enabled(active);
                let _ = m.set_text(crate::tray_label("power_cancel"));
            }
        }
    }
}
pub fn cancel(app: &AppHandle) {
    app.state::<Controller>().0.lock().take();
    tray(app, false)
}
/// Vetoes that hold even while the plan waits: battery, the phone, a pending update.
fn vetoed(state: &AppState) -> bool {
    crate::agenda::battery()
        || crate::remote_preview::active()
        || state.mobile.running()
        || (!MOCK && crate::updater::read_pending().is_some())
}
/// The owner can see the countdown: the window is on screen and no game holds it.
fn on_screen(app: &AppHandle, state: &AppState) -> bool {
    !state.gamemode.status().active
        && app
            .get_webview_window("main")
            .is_some_and(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(true))
}
fn allowed(app: &AppHandle, state: &AppState) -> bool {
    !vetoed(state) && on_screen(app, state)
}
#[tauri::command]
pub fn power_simulated() -> bool {
    MOCK
}

#[tauri::command]
pub fn arm_power(
    app: AppHandle,
    state: State<'_, AppState>,
    action: String,
    ids: Vec<Uuid>,
) -> Result<Uuid, ()> {
    if !allowed(&app, &state) || !matches!(action.as_str(), "sleep" | "off") || ids.is_empty() {
        return Err(());
    }
    let snapshot = state.queue.snapshot();
    let jobs: HashSet<_> = ids.into_iter().collect();
    let waiting: Vec<_> = snapshot.iter().filter(|j| !j.state.is_terminal()).collect();
    if jobs.len() != waiting.len()
        || waiting.iter().any(|j| {
            !jobs.contains(&j.id)
                || j.remote_origin.is_some()
                || j.delivery.is_some()
                || j.not_before.is_some()
                || j.state == JobState::Paused
        })
    {
        return Err(());
    }
    let id = Uuid::new_v4();
    *app.state::<Controller>().0.lock() = Some(Plan {
        id,
        sleep: action == "sleep",
        known: snapshot.iter().map(|j| j.id).collect(),
        jobs,
        touched: Instant::now(),
        countdown: None,
        held: false,
    });
    tray(&app, true);
    Ok(id)
}

/// Heartbeat of a waiting plan. A hidden window's timers may wake about once a minute.
const HELD_BEAT: Duration = Duration::from_secs(90);

/// Whether the plan lost its heartbeat.
fn expired(plan: &Plan, now: Instant) -> bool {
    let limit = if plan.held {
        HELD_BEAT
    } else {
        Duration::from_secs(5)
    };
    now.duration_since(plan.touched) > limit
}

/// Seconds left (60..=0), -1 while jobs run, -2 while held. Holding keeps the plan without a
/// countdown; the 60 s start over once the window is back, so nothing fires unseen.
fn seconds(plan: &mut Plan, now: Instant, finished: bool, hold: bool) -> Result<i32, ()> {
    let limit = if plan.held {
        HELD_BEAT
    } else {
        Duration::from_secs(4)
    };
    if now.duration_since(plan.touched) > limit {
        return Err(());
    }
    plan.touched = now;
    plan.held = hold;
    if hold {
        plan.countdown = None;
        return Ok(-2);
    }
    if !finished {
        return if plan.countdown.is_some() {
            Err(())
        } else {
            Ok(-1)
        };
    }
    let start = *plan.countdown.get_or_insert(now);
    Ok(60i32.saturating_sub(now.duration_since(start).as_secs().min(60) as i32))
}
#[tauri::command]
pub fn tick_power(
    app: AppHandle,
    state: State<'_, AppState>,
    id: Uuid,
    stop: bool,
    hold: Option<bool>,
) -> Result<i32, ()> {
    // Waiting does not need the window on screen nor the end of Game Mode; counting does.
    let hold = hold.unwrap_or(false);
    let permit = !stop && !vetoed(&state) && (hold || on_screen(&app, &state));
    let ctrl = app.state::<Controller>();
    let mut lock = ctrl.0.lock();
    let p = lock.as_mut().filter(|p| p.id == id).ok_or(())?;
    let current = state.queue.snapshot();
    let linked: Vec<_> = current.iter().filter(|j| p.jobs.contains(&j.id)).collect();
    let invalid = !permit
        || current.iter().any(|j| {
            !p.known.contains(&j.id) || (!p.jobs.contains(&j.id) && !j.state.is_terminal())
        })
        || linked.len() != p.jobs.len()
        || linked.iter().any(|j| {
            j.remote_origin.is_some()
                || j.delivery.is_some()
                || j.not_before.is_some()
                || matches!(
                    j.state,
                    JobState::Paused | JobState::Canceled | JobState::Failed
                )
        });
    let result = if invalid {
        Err(())
    } else {
        seconds(
            p,
            Instant::now(),
            linked.iter().all(|j| j.state == JobState::Done),
            hold,
        )
    };
    if let Ok(n @ 1..=60) = result {
        let label = crate::tray_label("power_cancel");
        let verb = if MOCK {
            tr!("Simulação", "Simulation", "Simulación")
        } else if p.sleep {
            tr!("Suspender", "Sleep", "Suspender")
        } else {
            tr!("Desligar", "Shut down", "Apagar")
        };
        drop(lock);
        if let Some(items) = app.try_state::<crate::TrayItems>() {
            for item in &items.0 {
                if item.id().as_ref() == "power_cancel" {
                    let _ = item.set_text(format!("{label} · {verb} · {n} s"));
                }
            }
        }
        return result;
    }
    if result.is_ok_and(|n| n != 0) {
        return result;
    }
    let known = p.known.clone();
    let completed = p.jobs.clone();
    let sleep = p.sleep;
    lock.take();
    drop(lock);
    tray(&app, false);
    let _reservation = crate::queue::RESERVE.lock();
    let snapshot = state.queue.snapshot();
    if result.is_err()
        || !allowed(&app, &state)
        || snapshot
            .iter()
            .any(|j| !known.contains(&j.id) || !j.state.is_terminal())
        || snapshot
            .iter()
            .filter(|j| completed.contains(&j.id) && j.state == JobState::Done)
            .count()
            != completed.len()
    {
        return Err(());
    }
    if !MOCK {
        request(sleep)?
    }
    Ok(0)
}

#[cfg(windows)]
fn request(sleep: bool) -> Result<(), ()> {
    use std::os::windows::process::CommandExt;
    if sleep {
        // No hibernation, no forced suspension, keep wake events.
        return if unsafe { windows_sys::Win32::System::Power::SetSuspendState(0, 0, 0) } != 0 {
            Ok(())
        } else {
            Err(())
        };
    }
    let system = std::env::var_os("SystemRoot").ok_or(())?;
    let result = std::process::Command::new(
        std::path::PathBuf::from(system)
            .join("System32")
            .join("shutdown.exe"),
    )
    .args(["/s", "/t", "0"])
    .creation_flags(0x08000000)
    .status()
    .map_err(|_| ())?;
    result.success().then_some(()).ok_or(())
}
#[cfg(target_os = "macos")]
fn request(sleep: bool) -> Result<(), ()> {
    let script = if sleep {
        "tell application \"System Events\" to sleep"
    } else {
        "tell application \"System Events\" to shut down"
    };
    std::process::Command::new("/usr/bin/osascript")
        .args(["-e", script])
        .status()
        .map_err(|_| ())?
        .success()
        .then_some(())
        .ok_or(())
}
#[cfg(target_os = "linux")]
fn request(sleep: bool) -> Result<(), ()> {
    crate::paths::system_command("systemctl")
        .args([
            "--no-ask-password",
            if sleep { "suspend" } else { "poweroff" },
        ])
        .status()
        .map_err(|_| ())?
        .success()
        .then_some(())
        .ok_or(())
}

pub fn watch(app: AppHandle) {
    std::thread::spawn(move || {
        #[cfg(windows)]
        let mut holding = false;
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let c = app.state::<Controller>();
            let expired =
                c.0.lock()
                    .as_ref()
                    .is_some_and(|p| expired(p, Instant::now()));
            if expired {
                cancel(&app)
            }
            #[cfg(windows)]
            if !MOCK {
                use windows_sys::Win32::System::Power::{
                    SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED,
                };
                let state = app.state::<AppState>();
                let inhibit = state.settings.read().agenda.stay_awake;
                let needed = inhibit && (state.queue.has_active_jobs() || state.mobile.busy());
                if holding != needed {
                    // Windows associates the request with this dedicated thread and releases it at process exit.
                    let ok = unsafe {
                        SetThreadExecutionState(if needed {
                            ES_CONTINUOUS | ES_SYSTEM_REQUIRED
                        } else {
                            ES_CONTINUOUS
                        })
                    };
                    if ok != 0 {
                        holding = needed
                    }
                }
            }
        }
    });
}
#[test]
fn countdown_needs_visible_heartbeat() {
    let now = Instant::now();
    let mut plan = Plan {
        id: Uuid::new_v4(),
        known: HashSet::new(),
        jobs: HashSet::new(),
        sleep: true,
        touched: now,
        countdown: None,
        held: false,
    };
    assert_eq!(seconds(&mut plan, now, false, false), Ok(-1));
    for i in 0..=60 {
        assert_eq!(
            seconds(&mut plan, now + Duration::from_secs(i), true, false),
            Ok(60 - i as i32)
        );
    }
    assert_eq!(
        seconds(&mut plan, now + Duration::from_secs(68), true, false),
        Err(())
    );
    assert!(MOCK)
}

#[test]
fn a_held_plan_waits_without_counting_and_survives_slow_timers() {
    let t0 = Instant::now();
    let at = |s: u64| t0 + Duration::from_secs(s);
    let mut plan = Plan {
        id: Uuid::new_v4(),
        known: HashSet::new(),
        jobs: HashSet::new(),
        sleep: true,
        touched: t0,
        countdown: None,
        held: false,
    };
    // The countdown had started; holding stops it and nothing counts while held.
    assert_eq!(seconds(&mut plan, at(0), true, false), Ok(60));
    assert_eq!(seconds(&mut plan, at(3), true, true), Ok(-2));
    // A hidden window's timers may wake about once a minute.
    assert_eq!(seconds(&mut plan, at(66), true, true), Ok(-2));
    assert!(!expired(&plan, at(66 + 85)));
    assert!(expired(&plan, at(66 + 95)));
    // Back on screen, the 60 s countdown starts over, never where it stopped.
    assert_eq!(seconds(&mut plan, at(66 + 80), true, false), Ok(60));
    assert_eq!(seconds(&mut plan, at(66 + 83), true, false), Ok(57));
    // Without the hold, the 4 s heartbeat applies again.
    assert!(expired(&plan, at(66 + 89)));
    assert_eq!(seconds(&mut plan, at(66 + 89), true, false), Err(()));
}
