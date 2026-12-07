use brulion_app_ui::memory::{
    MemoryPolicy, MemoryPolicyConfig, MemoryPolicyEvent, Presence, RELEASE_DELAY_MS,
};

struct Harness {
    policy: MemoryPolicy,
    let_go: Vec<bool>,
    released: Vec<bool>,
    in_use: usize,
    idle: usize,
    limits: usize,
    release_caches: Vec<bool>,
    release_now: usize,
    release_all: usize,
}

impl Harness {
    fn new() -> Self {
        let mut policy = MemoryPolicy::default();
        policy.set_follows_application(false);
        policy.set_has_host(true);
        policy.set_saves_memory(true, 0);
        policy.set_unfocused_ms(120);
        policy.set_hidden_ms(40);
        policy.set_start_ms(40);
        let _ = policy.take_events();
        Self {
            policy,
            let_go: Vec::new(),
            released: Vec::new(),
            in_use: 0,
            idle: 0,
            limits: 0,
            release_caches: Vec::new(),
            release_now: 0,
            release_all: 0,
        }
    }

    fn drain(&mut self) {
        for ev in self.policy.take_events() {
            match ev {
                MemoryPolicyEvent::InUseChanged => self.in_use += 1,
                MemoryPolicyEvent::LimitsChanged => self.limits += 1,
                MemoryPolicyEvent::LetGo { hidden } => self.let_go.push(hidden),
                MemoryPolicyEvent::Released { hidden } => self.released.push(hidden),
                MemoryPolicyEvent::Idle => self.idle += 1,
                MemoryPolicyEvent::ReleaseCaches { hidden } => self.release_caches.push(hidden),
                MemoryPolicyEvent::ReleaseMemoryNow => self.release_now += 1,
                MemoryPolicyEvent::ReleaseMemoryAll => self.release_all += 1,
            }
        }
    }

    fn advance(&mut self, now_ms: u64) {
        self.policy.advance(now_ms);
        self.drain();
    }
}

#[test]
fn ready_at_once_by_default() {
    let mut policy = MemoryPolicy::default();
    policy.set_follows_application(false);
    policy.set_hidden_ms(40);
    assert!(!policy.saves_memory());
    assert!(policy.keeps_everything());
    assert_eq!(policy.kept_views(), -1);
    assert_eq!(policy.hidden_view_ms(), 0);

    policy.set_idle_ms(20, 0);
    policy.used(0);
    policy.set_state(false, false, 0);
    policy.advance(500);
    let evs = policy.take_events();
    assert!(
        !evs.iter()
            .any(|e| matches!(e, MemoryPolicyEvent::LetGo { .. }))
    );
    assert!(!evs.iter().any(|e| matches!(e, MemoryPolicyEvent::Idle)));
    assert!(policy.build_ahead());

    policy.set_away(true, true, 500);
    assert!(
        !policy
            .take_events()
            .iter()
            .any(|e| matches!(e, MemoryPolicyEvent::LetGo { .. }))
    );

    // Low memory still lets go in speed-first mode.
    policy.low_on_memory(600);
    assert!(
        policy
            .take_events()
            .iter()
            .any(|e| matches!(e, MemoryPolicyEvent::LetGo { .. }))
    );

    // Turning "Save memory" on activates limits and letting go.
    policy.set_saves_memory(true, 700);
    let evs = policy.take_events();
    assert!(evs.contains(&MemoryPolicyEvent::LimitsChanged));
    assert!(!policy.keeps_everything());
    assert_eq!(policy.kept_views(), 3);
    assert_eq!(policy.hidden_view_ms(), 5 * 60 * 1000);
    policy.set_away(true, true, 800);
    assert!(
        policy
            .take_events()
            .iter()
            .any(|e| matches!(e, MemoryPolicyEvent::LetGo { hidden: true }))
    );
}

#[test]
fn low_memory_on_the_desktop() {
    let mut policy = MemoryPolicy::default();
    policy.set_follows_application(false);
    let count_let_go = |p: &mut MemoryPolicy| {
        p.take_events()
            .into_iter()
            .filter(|e| matches!(e, MemoryPolicyEvent::LetGo { .. }))
            .count()
    };
    policy.check_system_memory(false, 0);
    assert_eq!(count_let_go(&mut policy), 0);
    policy.check_system_memory(true, 10);
    policy.check_system_memory(true, 20);
    assert_eq!(count_let_go(&mut policy), 1);
    policy.check_system_memory(false, 30);
    policy.check_system_memory(true, 40);
    assert_eq!(count_let_go(&mut policy), 1);
}

#[test]
fn defaults() {
    let mut policy = MemoryPolicy::default();
    policy.set_saves_memory(true, 0);
    let _ = policy.take_events();
    assert!(!policy.switched_off());
    assert!(policy.in_use());
    assert!(policy.build_ahead());
    assert_eq!(policy.kept_views(), 3);
    assert_eq!(policy.hidden_view_ms(), 5 * 60 * 1000);
    assert_eq!(policy.unfocused_ms(), 60 * 1000);
    assert_eq!(policy.hidden_ms(), 8 * 1000);
    assert_eq!(policy.start_ms(), 20 * 1000);
    assert_eq!(policy.idle_ms(), 12 * 1000);

    policy.set_kept_views(1);
    policy.set_kept_views(1);
    policy.set_hidden_view_ms(1000);
    let limits = policy
        .take_events()
        .into_iter()
        .filter(|&e| e == MemoryPolicyEvent::LimitsChanged)
        .count();
    assert_eq!(limits, 2);
    assert_eq!(policy.kept_views(), 1);
    assert_eq!(policy.hidden_view_ms(), 1000);
}

#[test]
fn in_front_is_in_use() {
    let mut h = Harness::new();
    h.policy.set_state(true, true, 0);
    h.advance(200);
    assert!(h.policy.in_use());
    assert!(h.let_go.is_empty());
    assert_eq!(h.policy.runs(), 0);
}

#[test]
fn never_in_front_stays_in_use() {
    let mut h = Harness::new();
    h.policy.set_state(false, true, 0);
    h.advance(200);
    assert!(h.policy.in_use());
    assert!(h.let_go.is_empty());
}

#[test]
fn another_program_in_front() {
    let mut h = Harness::new();
    h.policy.set_state(true, true, 0);
    h.policy.set_state(false, true, 0);
    h.drain();
    assert!(h.policy.in_use());
    h.advance(60);
    assert!(h.policy.in_use());
    assert!(h.let_go.is_empty());

    h.advance(120);
    assert_eq!(h.let_go, vec![false]);
    assert!(!h.policy.in_use());
    assert!(!h.policy.build_ahead());
    assert_eq!(h.in_use, 1);

    h.advance(120 + RELEASE_DELAY_MS);
    assert_eq!(h.released, vec![false]);
    assert_eq!(h.release_caches, vec![false]);
    assert_eq!(h.release_all, 1);
    assert_eq!(h.limits, 0);

    h.advance(1000);
    assert_eq!(h.let_go.len(), 1);

    h.policy.set_state(true, true, 1000);
    h.drain();
    assert!(h.policy.in_use());
    assert_eq!(h.in_use, 2);
}

#[test]
fn back_in_time_is_not_away() {
    let mut h = Harness::new();
    h.policy.set_state(true, true, 0);
    h.policy.set_state(false, true, 0);
    h.advance(40);
    h.policy.set_state(true, true, 40);
    h.advance(300);
    assert!(h.policy.in_use());
    assert!(h.let_go.is_empty());
    assert_eq!(h.in_use, 0);
}

#[test]
fn no_window_shown() {
    let mut h = Harness::new();
    h.policy.set_state(true, true, 0);
    h.policy.set_state(false, false, 0);
    h.advance(40);
    assert_eq!(h.let_go, vec![true]);
    assert!(!h.policy.in_use());
    h.advance(40 + RELEASE_DELAY_MS);
    assert_eq!(h.released, vec![true]);
    assert_eq!(h.release_caches, vec![true]);
}

#[test]
fn hidden_after_unfocused() {
    let mut h = Harness::new();
    h.policy.set_state(true, true, 0);
    h.policy.set_state(false, true, 0);
    h.advance(120);
    assert_eq!(h.let_go, vec![false]);

    h.policy.set_state(false, false, 120);
    h.advance(160);
    assert_eq!(h.let_go, vec![false, true]);

    h.policy.set_state(false, true, 160);
    h.policy.set_state(false, false, 170);
    h.advance(400);
    assert_eq!(h.let_go.len(), 2);
    assert_eq!(h.in_use, 1);
}

#[test]
fn shown_again_before_the_hidden_round() {
    let mut h = Harness::new();
    h.policy.set_state(true, true, 0);
    h.policy.set_state(false, true, 0);
    h.advance(120);
    assert_eq!(h.let_go.len(), 1);
    h.policy.set_state(false, false, 120);
    h.policy.set_state(false, true, 130);
    h.advance(400);
    assert_eq!(h.let_go.len(), 1);
}

#[test]
fn started_without_a_window() {
    let mut h = Harness::new();
    h.policy.set_start_ms(160);
    h.policy.set_state(false, false, 0);
    h.advance(80);
    assert!(h.let_go.is_empty());
    h.advance(160);
    assert_eq!(h.let_go, vec![true]);
}

#[test]
fn a_start_that_gets_its_window() {
    let mut h = Harness::new();
    h.policy.set_state(false, false, 0);
    h.policy.set_state(false, true, 10);
    h.advance(200);
    assert!(h.policy.in_use());
    assert!(h.let_go.is_empty());
}

#[test]
fn let_go_now() {
    let mut h = Harness::new();
    h.policy.set_state(true, true, 0);
    h.policy.let_go_now(false, 10);
    h.drain();
    assert_eq!(h.let_go, vec![false]);
    assert!(h.policy.in_use());
    assert_eq!(h.policy.runs(), 1);

    h.policy.let_go_now(true, 20);
    h.drain();
    assert_eq!(h.let_go, vec![false, true]);
    // Coalesced into one release with hidden=true at 20 + RELEASE_DELAY_MS.
    h.advance(20 + RELEASE_DELAY_MS);
    assert_eq!(h.released, vec![true]);
    h.advance(1000);
    assert_eq!(h.released.len(), 1);
}

#[test]
fn not_used_for_a_while() {
    let mut h = Harness::new();
    h.policy.set_idle_ms(150, 0);
    h.advance(300);
    assert_eq!(h.idle, 0); // no window shown yet

    h.policy.set_state(true, true, 300);
    h.advance(450);
    assert_eq!(h.idle, 1);
    assert!(h.policy.in_use());
    assert!(h.let_go.is_empty());
    h.advance(900);
    assert_eq!(h.idle, 1);

    // Periodic activity keeps resetting the idle deadline.
    let mut t = 900;
    for _ in 0..6 {
        h.policy.used(t);
        t += 50;
        h.advance(t);
    }
    assert_eq!(h.idle, 1);
    t += 150;
    h.advance(t);
    assert_eq!(h.idle, 2);

    // Away: idle does not fire.
    h.policy.set_away(true, false, t);
    h.policy.used(t);
    h.advance(t + 400);
    assert_eq!(h.idle, 2);

    // idle_ms = 0: never fires.
    t += 400;
    h.policy.set_away(false, false, t);
    h.policy.set_idle_ms(0, t);
    h.policy.used(t);
    h.advance(t + 400);
    assert_eq!(h.idle, 2);
}

#[test]
fn set_away() {
    let mut h = Harness::new();
    h.policy.set_follows_application(true);
    h.policy.set_away(true, false, 0);
    h.drain();
    assert!(!h.policy.in_use());
    assert!(!h.policy.build_ahead());
    assert_eq!(h.let_go, vec![false]);
    assert_eq!(h.in_use, 1);

    h.policy.set_away(true, true, 10);
    h.drain();
    assert_eq!(h.let_go, vec![false, true]);
    assert_eq!(h.in_use, 1);
    h.advance(10 + RELEASE_DELAY_MS);
    assert_eq!(h.released, vec![true]);

    h.policy.set_away(false, false, 500);
    h.drain();
    assert!(h.policy.in_use());
    assert_eq!(h.in_use, 2);
    h.policy.set_away(false, false, 510);
    h.drain();
    assert_eq!(h.in_use, 2);
    assert_eq!(h.let_go.len(), 2);
}

#[test]
fn config_from_env_and_presence_release_now() {
    let cfg = MemoryPolicyConfig::from_env(|k| match k {
        "BRULION_MEMORY_POLICY" => Some("0".into()),
        "BRULION_AWAY_MS" => Some("500".into()),
        "BRULION_HIDDEN_VIEW_MS" => Some("9000".into()),
        "BRULION_IDLE_MS" => Some("0".into()),
        _ => None,
    });
    assert!(cfg.switched_off);
    assert_eq!(cfg.unfocused_ms, 500);
    assert_eq!(cfg.hidden_ms, 500);
    assert_eq!(cfg.start_ms, 500);
    assert_eq!(cfg.hidden_view_ms, 9000);
    assert_eq!(cfg.idle_ms, 0);

    let mut off = MemoryPolicy::new(cfg);
    off.set_saves_memory(true, 0);
    assert!(off.keeps_everything());
    off.let_go_now(true, 0);
    assert_eq!(off.runs(), 0);

    let mut h = Harness::new();
    h.policy.set_follows_application(true);
    h.policy.evaluate_presence(Presence::InFront, 0);
    h.drain();
    assert_eq!(h.release_now, 0);
    h.policy.evaluate_presence(Presence::Shown, 10);
    h.drain();
    assert_eq!(h.release_now, 1);
    // Staying out of foreground does not release again.
    h.policy.evaluate_presence(Presence::Away, 20);
    h.drain();
    assert_eq!(h.release_now, 1);
}
