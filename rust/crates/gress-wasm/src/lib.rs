//! 本草＋演化論 web 薄殼（WASM 匯出層）。
//!
//! 兩款獨立遊戲層共用薄殼、規則零共用。JS 只送命令、讀 JSON 投影。
//! 本草命令 (kind,a,b,c,d)：1=ask(colors a,b; target c; mode d/10, pick d%10)
//! 2=predict(color a, 9=跳過) 3=guess(a,b) 4=follow(a) 5=next_round
//! 演化論命令：1=create(card a) 2=add_trait(card a, choice b, target_seat c,
//! target_species d/100, partner d%100，99=無) 3=pass 4=feed(species a)
//! 5=attack(species a, target_seat b, target_species c)
//! 6=use_trait(species a, action b, target_seat c, target_species d)

use evolution_core::{Command as EvCommand, EvolutionGame};
use herbalism_core::{Command as HbCommand, HerbalismGame};
use std::cell::RefCell;

thread_local! {
    static HB: RefCell<Option<HerbalismGame>> = const { RefCell::new(None) };
    static EV: RefCell<Option<EvolutionGame>> = const { RefCell::new(None) };
    static BUFFER: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

fn set_buffer(text: String) -> u32 {
    BUFFER.with(|b| {
        let mut b = b.borrow_mut();
        *b = text.into_bytes();
        b.len() as u32
    })
}

fn join(lo: u32, hi: u32) -> u64 {
    (u64::from(hi) << 32) | u64::from(lo)
}

#[no_mangle]
pub extern "C" fn hb_new(seed_lo: u32, seed_hi: u32, started_lo: u32, started_hi: u32) {
    let seed = join(seed_lo, seed_hi);
    let started = join(started_lo, started_hi);
    HB.with(|g| {
        *g.borrow_mut() = Some(HerbalismGame::new(
            seed,
            format!("herbalism-{seed}-{started}"),
            "local",
            "Player",
            (started != 0).then_some(started),
        ))
    });
}

#[no_mangle]
pub extern "C" fn hb_command(kind: u32, a: u32, b: u32, c: u32, d: u32) -> i32 {
    let cmd = match kind {
        1 => HbCommand::Ask {
            seat: 0,
            colors: [a as usize, b as usize],
            target: c as usize,
            mode: (d / 10) as u8,
            pick: (d % 10) as usize,
        },
        2 => HbCommand::Predict { seat: 0, color: (a < 4).then_some(a as usize) },
        3 => HbCommand::Guess { seat: 0, colors: [a as usize, b as usize] },
        4 => HbCommand::Follow { seat: 0, follow: a != 0 },
        5 => HbCommand::NextRound { seat: 0 },
        _ => return -1,
    };
    HB.with(|g| {
        let mut g = g.borrow_mut();
        match g.as_mut() {
            Some(game) => match game.apply(cmd) {
                Ok(()) => 0,
                Err(e) => -(e as i32) - 1,
            },
            None => -1,
        }
    })
}

#[no_mangle]
pub extern "C" fn hb_projection() -> u32 {
    HB.with(|g| match g.borrow().as_ref() {
        Some(game) => set_buffer(game.projection_json()),
        None => set_buffer("{}".to_string()),
    })
}

#[no_mangle]
pub extern "C" fn hb_finish_record(ended_lo: u32, ended_hi: u32) -> u32 {
    let ended = join(ended_lo, ended_hi);
    HB.with(|g| {
        let mut g = g.borrow_mut();
        match g.as_mut() {
            Some(game) => match game.finish_record((ended != 0).then_some(ended)) {
                Ok(record) => set_buffer(record.to_json()),
                Err(_) => 0,
            },
            None => 0,
        }
    })
}

#[no_mangle]
pub extern "C" fn hb_save_snapshot(now_lo: u32, now_hi: u32) -> u32 {
    let now = join(now_lo, now_hi);
    HB.with(|g| match g.borrow().as_ref() {
        Some(game) => match game.save_snapshot("herbalism-autosave", (now != 0).then_some(now)) {
            Ok(snap) => set_buffer(snap.to_json()),
            Err(_) => 0,
        },
        None => 0,
    })
}

#[no_mangle]
pub extern "C" fn ev_new(seed_lo: u32, seed_hi: u32, started_lo: u32, started_hi: u32) {
    let seed = join(seed_lo, seed_hi);
    let started = join(started_lo, started_hi);
    EV.with(|g| {
        *g.borrow_mut() = Some(EvolutionGame::new(
            seed,
            format!("evolution-{seed}-{started}"),
            "local",
            "Player",
            (started != 0).then_some(started),
        ))
    });
}

#[no_mangle]
pub extern "C" fn ev_command(kind: u32, a: u32, b: u32, c: u32, d: u32) -> i32 {
    let cmd = match kind {
        1 => EvCommand::CreateSpecies { seat: 0, card: a as usize },
        2 => EvCommand::AddTrait {
            seat: 0,
            card: a as usize,
            choice: b as usize,
            target_seat: c as usize,
            target_species: (d / 100) as usize,
            partner: (d % 100 != 99).then_some((d % 100) as usize),
        },
        3 => EvCommand::Pass { seat: 0 },
        4 => EvCommand::Feed { seat: 0, species: a as usize },
        5 => EvCommand::Attack {
            seat: 0,
            species: a as usize,
            target_seat: b as usize,
            target_species: c as usize,
        },
        6 => EvCommand::UseTrait {
            seat: 0,
            species: a as usize,
            action: b as u8,
            target_seat: c as usize,
            target_species: d as usize,
        },
        _ => return -1,
    };
    EV.with(|g| {
        let mut g = g.borrow_mut();
        match g.as_mut() {
            Some(game) => match game.apply(cmd) {
                Ok(()) => 0,
                Err(e) => -(e as i32) - 1,
            },
            None => -1,
        }
    })
}

#[no_mangle]
pub extern "C" fn ev_projection() -> u32 {
    EV.with(|g| match g.borrow().as_ref() {
        Some(game) => set_buffer(game.projection_json()),
        None => set_buffer("{}".to_string()),
    })
}

#[no_mangle]
pub extern "C" fn ev_finish_record(ended_lo: u32, ended_hi: u32) -> u32 {
    let ended = join(ended_lo, ended_hi);
    EV.with(|g| {
        let mut g = g.borrow_mut();
        match g.as_mut() {
            Some(game) => match game.finish_record((ended != 0).then_some(ended)) {
                Ok(record) => set_buffer(record.to_json()),
                Err(_) => 0,
            },
            None => 0,
        }
    })
}

#[no_mangle]
pub extern "C" fn ev_save_snapshot(now_lo: u32, now_hi: u32) -> u32 {
    let now = join(now_lo, now_hi);
    EV.with(|g| match g.borrow().as_ref() {
        Some(game) => match game.save_snapshot("evolution-autosave", (now != 0).then_some(now)) {
            Ok(snap) => set_buffer(snap.to_json()),
            Err(_) => 0,
        },
        None => 0,
    })
}

#[no_mangle]
pub extern "C" fn gress_buffer_ptr() -> *const u8 {
    BUFFER.with(|b| b.borrow().as_ptr())
}
