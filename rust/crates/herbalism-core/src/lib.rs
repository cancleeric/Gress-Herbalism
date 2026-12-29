//! 本草 Herbalism 遊戲核心（四層架構的遊戲層，獨立於演化論）。
//!
//! 平台 boardgamegroup ＞ 遊戲（本 crate）＞ 桌遊核心 boardgame-core ＞
//! 颶風遊戲引擎。規則依原 repo `docs/本草/GAME_RULES.md` v3.2 純文字閱讀
//! 從零翻寫：14 張牌（紅2黃3綠4藍5）、2 蓋牌、問牌三式、問後預測、
//! 猜牌＋跟猜、計分首達 7 分。單人＋3 Bot 補位（4 人局）。
//! 亂數走 boardgame-core re-export 的引擎 `Rng`；記錄走 core
//! `GameSession/GameRecord`；存檔走 core `SaveSnapshot`。JS 只投影／送命令。

use boardgame_core::save::SaveSnapshot;
use boardgame_core::session::{
    GameRecord, GameResult, GameSession, Outcome, PlayerRef, PlayerScore,
};
use boardgame_core::{Deck, Hand, Rng};

pub const GAME_ID: &str = "herbalism";
pub const GAME_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const STATE_VERSION: u32 = 1;
pub const PLAYERS: usize = 4;
pub const WIN_SCORE: i64 = 7;
/// 各色總張數：紅、黃、綠、藍。
pub const COLOR_TOTALS: [usize; 4] = [2, 3, 4, 5];
pub const COLOR_NAMES: [&str; 4] = ["red", "yellow", "green", "blue"];
pub const COLOR_ZH: [&str; 4] = ["紅", "黃", "綠", "藍"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// 等當前玩家選問牌或猜牌。
    Turn,
    /// 問牌後：預測（可跳過）→結束回合。
    PostQuestion,
    /// 猜牌後：其他活躍玩家逐位決定跟猜。
    FollowGuess,
    /// 當局結束，等下一局。
    RoundEnd,
    /// 整場結束（有人達 7 分）。
    Finished,
}
impl Phase {
    pub fn as_str(&self) -> &'static str {
        match self {
            Phase::Turn => "turn",
            Phase::PostQuestion => "post_question",
            Phase::FollowGuess => "follow_guess",
            Phase::RoundEnd => "round_end",
            Phase::Finished => "finished",
        }
    }
}

/// 問牌方式：0=兩色各一張 1=其中一色全部 2=給一色一張要另一色全部。
/// mode 1/2 時 `pick` 指明選的是兩色中的哪一個（0=第一色 1=第二色；
/// mode 2 的 pick 是「給出」的色，要的是另一色）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Ask { seat: usize, colors: [usize; 2], target: usize, mode: u8, pick: usize },
    Predict { seat: usize, color: Option<usize> },
    Guess { seat: usize, colors: [usize; 2] },
    Follow { seat: usize, follow: bool },
    NextRound { seat: usize },
}
impl Command {
    fn seat(&self) -> usize {
        match *self {
            Command::Ask { seat, .. }
            | Command::Predict { seat, .. }
            | Command::Guess { seat, .. }
            | Command::Follow { seat, .. }
            | Command::NextRound { seat } => seat,
        }
    }
    fn kind(&self) -> &'static str {
        match self {
            Command::Ask { .. } => "ask",
            Command::Predict { .. } => "predict",
            Command::Guess { .. } => "guess",
            Command::Follow { .. } => "follow",
            Command::NextRound { .. } => "next_round",
        }
    }
    fn payload(&self) -> String {
        match *self {
            Command::Ask { colors, target, mode, pick, .. } => {
                format!("{{\"colors\":[{},{}],\"target\":{target},\"mode\":{mode},\"pick\":{pick}}}", colors[0], colors[1])
            }
            Command::Predict { color, .. } => match color {
                Some(c) => format!("{{\"color\":{c}}}"),
                None => "{\"color\":null}".to_string(),
            },
            Command::Guess { colors, .. } => {
                format!("{{\"colors\":[{},{}]}}", colors[0], colors[1])
            }
            Command::Follow { follow, .. } => format!("{{\"follow\":{follow}}}"),
            Command::NextRound { .. } => "{}".to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveError {
    GameOver,
    WrongPhase,
    NotYourTurn,
    BadColor,
    SameColors,
    BadTarget,
    MustGuess,
    NoSuchCard,
    BadMode,
}

#[derive(Debug, Clone)]
struct Player {
    hand: Hand<usize>,
    active: bool,
    score: i64,
}

pub struct HerbalismGame {
    rng: Rng,
    seed: u64,
    players: Vec<Player>,
    hidden: [usize; 2],
    phase: Phase,
    current: usize,
    round: u32,
    round_starter: usize,
    last_actor: usize,
    asks_this_round: u32,
    predictions: Vec<(usize, usize)>,
    guesser: Option<usize>,
    guess_colors: [usize; 2],
    follow_queue: Vec<usize>,
    followers: Vec<usize>,
    revealed: bool,
    winner: Option<usize>,
    log: Vec<String>,
    session: GameSession,
}

fn rng_from_seed(seed: u64) -> Rng {
    Rng::new((seed ^ (seed >> 32)) as u32)
}

impl HerbalismGame {
    pub fn new(
        seed: u64,
        session_id: impl Into<String>,
        player_id: impl Into<String>,
        display_name: impl Into<String>,
        started_at_ms: Option<u64>,
    ) -> Self {
        let mut players_ref = vec![PlayerRef::new(0, player_id, display_name)];
        for seat in 1..PLAYERS {
            players_ref.push(PlayerRef::new(
                seat as u32,
                format!("bot-{seat}"),
                format!("Bot {seat}"),
            ));
        }
        let session = GameSession::new(
            session_id,
            GAME_ID,
            GAME_VERSION,
            "4p-bots",
            seed,
            players_ref,
            started_at_ms,
        )
        .expect("valid session");
        let mut game = Self {
            rng: rng_from_seed(seed),
            seed,
            players: (0..PLAYERS)
                .map(|_| Player { hand: Hand::new(), active: true, score: 0 })
                .collect(),
            hidden: [0, 0],
            phase: Phase::Turn,
            current: 0,
            round: 0,
            round_starter: 0,
            last_actor: 0,
            asks_this_round: 0,
            predictions: Vec::new(),
            guesser: None,
            guess_colors: [0, 0],
            follow_queue: Vec::new(),
            followers: Vec::new(),
            revealed: false,
            winner: None,
            log: Vec::new(),
            session,
        };
        game.start_round(0);
        game.run_bots();
        game
    }

    fn start_round(&mut self, starter: usize) {
        let mut cards: Vec<usize> = Vec::new();
        for (color, &n) in COLOR_TOTALS.iter().enumerate() {
            cards.extend(std::iter::repeat_n(color, n));
        }
        let mut deck = Deck::shuffled(cards, &mut self.rng);
        self.hidden = [deck.draw().unwrap(), deck.draw().unwrap()];
        for p in &mut self.players {
            p.hand = Hand::new();
            p.active = true;
        }
        // 剩 12 張平均發：4 人各 3 張，輪流發。
        let mut seat = starter;
        while let Some(card) = deck.draw() {
            self.players[seat].hand.add(card);
            seat = (seat + 1) % PLAYERS;
        }
        self.round += 1;
        self.round_starter = starter;
        self.current = starter;
        self.last_actor = starter;
        self.asks_this_round = 0;
        self.predictions.clear();
        self.guesser = None;
        self.follow_queue.clear();
        self.followers.clear();
        self.revealed = false;
        self.phase = Phase::Turn;
        self.log.push(format!("第 {} 局開始，{} 先行", self.round, seat_name(starter)));
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }
    pub fn current(&self) -> usize {
        self.current
    }
    pub fn winner(&self) -> Option<usize> {
        self.winner
    }
    pub fn scores(&self) -> Vec<i64> {
        self.players.iter().map(|p| p.score).collect()
    }
    fn active_count(&self) -> usize {
        self.players.iter().filter(|p| p.active).count()
    }

    /// 人類（seat 0）送命令；成功後 Bot 自動補位到下一個人類決策點。
    pub fn apply(&mut self, cmd: Command) -> Result<(), MoveError> {
        self.apply_raw(cmd)?;
        self.run_bots();
        Ok(())
    }

    fn apply_raw(&mut self, cmd: Command) -> Result<(), MoveError> {
        if self.phase == Phase::Finished {
            return Err(MoveError::GameOver);
        }
        match cmd {
            Command::Ask { seat, colors, target, mode, pick } => {
                self.expect_turn(seat)?;
                if self.active_count() == 1 {
                    return Err(MoveError::MustGuess);
                }
                if colors.iter().any(|&c| c >= 4) {
                    return Err(MoveError::BadColor);
                }
                if colors[0] == colors[1] {
                    return Err(MoveError::SameColors);
                }
                if target >= PLAYERS || target == seat {
                    return Err(MoveError::BadTarget);
                }
                if mode > 2 || pick > 1 {
                    return Err(MoveError::BadMode);
                }
                if mode == 2 && !self.players[seat].hand.cards().contains(&colors[pick]) {
                    return Err(MoveError::NoSuchCard);
                }
                self.record(cmd);
                self.do_ask(seat, colors, target, mode, pick);
                self.asks_this_round += 1;
                self.last_actor = seat;
                self.phase = Phase::PostQuestion;
                Ok(())
            }
            Command::Predict { seat, color } => {
                if self.phase != Phase::PostQuestion {
                    return Err(MoveError::WrongPhase);
                }
                if seat != self.current {
                    return Err(MoveError::NotYourTurn);
                }
                if let Some(c) = color {
                    if c >= 4 {
                        return Err(MoveError::BadColor);
                    }
                }
                self.record(cmd);
                match color {
                    Some(c) => {
                        self.predictions.push((seat, c));
                        self.log.push(format!("{} 預測蓋牌含{}", seat_name(seat), COLOR_ZH[c]));
                    }
                    None => self.log.push(format!("{} 不預測", seat_name(seat))),
                }
                self.advance_turn();
                Ok(())
            }
            Command::Guess { seat, colors } => {
                self.expect_turn(seat)?;
                if colors.iter().any(|&c| c >= 4) {
                    return Err(MoveError::BadColor);
                }
                self.record(cmd);
                self.guesser = Some(seat);
                self.guess_colors = colors;
                self.last_actor = seat;
                self.followers.clear();
                self.follow_queue = (1..PLAYERS)
                    .map(|i| (seat + i) % PLAYERS)
                    .filter(|&s| self.players[s].active)
                    .collect();
                self.log.push(format!(
                    "{} 猜蓋牌是 {}＋{}",
                    seat_name(seat),
                    COLOR_ZH[colors[0]],
                    COLOR_ZH[colors[1]]
                ));
                if self.follow_queue.is_empty() {
                    self.resolve_guess();
                } else {
                    self.phase = Phase::FollowGuess;
                    self.current = self.follow_queue[0];
                }
                Ok(())
            }
            Command::Follow { seat, follow } => {
                if self.phase != Phase::FollowGuess {
                    return Err(MoveError::WrongPhase);
                }
                if self.follow_queue.first() != Some(&seat) {
                    return Err(MoveError::NotYourTurn);
                }
                self.record(cmd);
                self.follow_queue.remove(0);
                if follow {
                    self.followers.push(seat);
                }
                self.log.push(format!(
                    "{} {}跟猜",
                    seat_name(seat),
                    if follow { "決定" } else { "不" }
                ));
                if self.follow_queue.is_empty() {
                    self.resolve_guess();
                } else {
                    self.current = self.follow_queue[0];
                }
                Ok(())
            }
            Command::NextRound { .. } => {
                if self.phase != Phase::RoundEnd {
                    return Err(MoveError::WrongPhase);
                }
                self.record(cmd);
                let starter = (self.last_actor + 1) % PLAYERS;
                self.start_round(starter);
                Ok(())
            }
        }
    }

    fn expect_turn(&self, seat: usize) -> Result<(), MoveError> {
        if self.phase != Phase::Turn {
            return Err(MoveError::WrongPhase);
        }
        if seat != self.current || !self.players[seat].active {
            return Err(MoveError::NotYourTurn);
        }
        Ok(())
    }

    fn record(&mut self, cmd: Command) {
        let _ = self.session.record_action(Some(cmd.seat() as u32), cmd.kind(), cmd.payload());
    }

    fn do_ask(&mut self, seat: usize, colors: [usize; 2], target: usize, mode: u8, pick: usize) {
        let mut got: Vec<usize> = Vec::new();
        match mode {
            0 => {
                for &c in &colors {
                    if let Some(card) = self.players[target].hand.remove_first(|x| *x == c) {
                        got.push(card);
                    }
                }
            }
            1 => {
                let c = colors[pick];
                while let Some(card) = self.players[target].hand.remove_first(|x| *x == c) {
                    got.push(card);
                }
            }
            _ => {
                let give = colors[pick];
                let want = colors[1 - pick];
                let card = self.players[seat].hand.remove_first(|x| *x == give).unwrap();
                self.players[target].hand.add(card);
                while let Some(card) = self.players[target].hand.remove_first(|x| *x == want) {
                    got.push(card);
                }
            }
        }
        let desc = if got.is_empty() {
            "沒有".to_string()
        } else {
            got.iter().map(|&c| COLOR_ZH[c]).collect::<Vec<_>>().join("、")
        };
        for card in got {
            self.players[seat].hand.add(card);
        }
        self.log.push(format!(
            "{} 向 {} 問 {}／{}（方式{}）→ {}",
            seat_name(seat),
            seat_name(target),
            COLOR_ZH[colors[0]],
            COLOR_ZH[colors[1]],
            mode + 1,
            desc
        ));
    }

    fn advance_turn(&mut self) {
        let mut next = self.current;
        loop {
            next = (next + 1) % PLAYERS;
            if self.players[next].active {
                break;
            }
        }
        self.current = next;
        self.phase = Phase::Turn;
    }

    fn resolve_guess(&mut self) {
        let guesser = self.guesser.take().unwrap();
        let mut guess = self.guess_colors;
        let mut hidden = self.hidden;
        guess.sort_unstable();
        hidden.sort_unstable();
        let correct = guess == hidden;
        if correct {
            self.revealed = true;
            self.players[guesser].score += 3;
            for &f in &self.followers {
                self.players[f].score += 1;
            }
            self.settle_predictions();
            self.log.push(format!(
                "猜對！蓋牌是 {}＋{}，{} +3，跟猜者各 +1",
                COLOR_ZH[self.hidden[0]],
                COLOR_ZH[self.hidden[1]],
                seat_name(guesser)
            ));
            self.end_round();
        } else {
            self.players[guesser].active = false;
            for &f in &self.followers.clone() {
                self.players[f].active = false;
                self.players[f].score = (self.players[f].score - 1).max(0);
            }
            self.log.push(format!(
                "猜錯，{} 與跟猜者退出當局，蓋牌保持隱藏",
                seat_name(guesser)
            ));
            if self.active_count() == 0 {
                self.settle_predictions();
                self.log.push("全員退出，當局結束，預測結算".to_string());
                self.end_round();
            } else {
                self.current = guesser;
                self.advance_turn();
            }
        }
        self.followers.clear();
    }

    fn settle_predictions(&mut self) {
        for (seat, color) in std::mem::take(&mut self.predictions) {
            if self.hidden.contains(&color) {
                self.players[seat].score += 1;
            } else {
                self.players[seat].score = (self.players[seat].score - 1).max(0);
            }
        }
    }

    fn end_round(&mut self) {
        let best = self.players.iter().map(|p| p.score).max().unwrap_or(0);
        if best >= WIN_SCORE {
            // 同分達門檻取分數最高、座位序先者（規則未明定平手，明標 staging 裁定）。
            self.winner = self.players.iter().position(|p| p.score == best);
            self.phase = Phase::Finished;
            self.log.push(format!("{} 達到 {} 分，整場獲勝", seat_name(self.winner.unwrap()), best));
        } else {
            self.phase = Phase::RoundEnd;
        }
    }

    // ---- Bot（啟發式，非原 AI 移植）----

    fn run_bots(&mut self) {
        for _ in 0..2000 {
            match self.phase {
                Phase::Turn if self.current != 0 => {
                    let cmd = self.bot_turn(self.current);
                    if self.apply_raw(cmd).is_err() {
                        break;
                    }
                }
                Phase::PostQuestion if self.current != 0 => {
                    let seat = self.current;
                    let color = self.bot_predict_color(seat);
                    if self.apply_raw(Command::Predict { seat, color }).is_err() {
                        break;
                    }
                }
                Phase::FollowGuess if self.follow_queue.first().is_some_and(|&s| s != 0) => {
                    let seat = self.follow_queue[0];
                    let follow = self.bot_follows(seat);
                    if self.apply_raw(Command::Follow { seat, follow }).is_err() {
                        break;
                    }
                }
                _ => break,
            }
        }
    }

    /// 依自己手牌估計各色「不在我手上」的剩餘量，猜最可能的蓋牌對。
    fn bot_best_guess(&self, seat: usize) -> [usize; 2] {
        let mut remaining = COLOR_TOTALS;
        for &c in self.players[seat].hand.cards() {
            remaining[c] = remaining[c].saturating_sub(1);
        }
        let mut best = [0, 0];
        let mut best_score = 0usize;
        for a in 0..4 {
            for b in a..4 {
                let score = if a == b {
                    remaining[a].saturating_sub(1) * remaining[a]
                } else {
                    remaining[a] * remaining[b]
                };
                if score > best_score {
                    best_score = score;
                    best = [a, b];
                }
            }
        }
        best
    }

    fn bot_predict_color(&self, seat: usize) -> Option<usize> {
        let guess = self.bot_best_guess(seat);
        Some(guess[0])
    }

    fn bot_follows(&mut self, _seat: usize) -> bool {
        // 0 分跟錯不扣分，較積極；其餘約四成跟。
        self.rng.next_u32() % 5 < 2
    }

    fn bot_turn(&mut self, seat: usize) -> Command {
        let must_guess = self.active_count() == 1;
        // 問得夠多或隨機起意就猜，保證對局推進。
        let want_guess = must_guess
            || self.asks_this_round >= 8
            || (self.asks_this_round >= 3 && self.rng.next_u32() % 4 == 0);
        if want_guess {
            return Command::Guess { seat, colors: self.bot_best_guess(seat) };
        }
        let guess = self.bot_best_guess(seat);
        let mut colors = guess;
        if colors[0] == colors[1] {
            colors[1] = (colors[0] + 1) % 4;
        }
        // 目標：手牌最多的其他玩家（含已退出者，規則允許）。
        let target = (0..PLAYERS)
            .filter(|&s| s != seat)
            .max_by_key(|&s| self.players[s].hand.len())
            .unwrap();
        Command::Ask { seat, colors, target, mode: 0, pick: 0 }
    }

    /// 全 Bot 自走一整場（測試用）：人類座位也交給 Bot 決策。
    pub fn play_out_with_bots(&mut self) {
        for _ in 0..5000 {
            match self.phase {
                Phase::Finished => break,
                Phase::RoundEnd => {
                    let _ = self.apply_raw(Command::NextRound { seat: 0 });
                }
                Phase::Turn => {
                    let cmd = self.bot_turn(self.current);
                    if self.apply_raw(cmd).is_err() {
                        break;
                    }
                }
                Phase::PostQuestion => {
                    let seat = self.current;
                    let color = self.bot_predict_color(seat);
                    if self.apply_raw(Command::Predict { seat, color }).is_err() {
                        break;
                    }
                }
                Phase::FollowGuess => {
                    let seat = self.follow_queue[0];
                    let follow = self.bot_follows(seat);
                    if self.apply_raw(Command::Follow { seat, follow }).is_err() {
                        break;
                    }
                }
            }
        }
    }

    // ---- 記錄／存檔／投影 ----

    pub fn finish_record(&mut self, ended_at_ms: Option<u64>) -> Result<GameRecord, String> {
        if !self.session.is_finished() {
            let finished = self.phase == Phase::Finished;
            let mut result = GameResult::new(
                if finished { Outcome::Win } else { Outcome::Abandoned },
                self.winner.map(|w| vec![w as u32]).unwrap_or_default(),
            );
            result.scores = self
                .players
                .iter()
                .enumerate()
                .map(|(seat, p)| PlayerScore { seat: seat as u32, score: p.score })
                .collect();
            result.reason = if finished {
                format!("reach_{WIN_SCORE}_points rounds={}", self.round)
            } else {
                "abandoned".to_string()
            };
            self.session.finish(result, ended_at_ms).map_err(|e| e.to_string())?;
        }
        let record = self.session.record().clone();
        record.validate().map_err(|e| e.to_string())?;
        Ok(record)
    }

    pub fn save_snapshot(&self, save_id: &str, now_ms: Option<u64>) -> Result<SaveSnapshot, String> {
        let payload = format!(
            "{{\"seed\":{},\"round\":{},\"scores\":[{}],\"phase\":\"{}\"}}",
            self.seed,
            self.round,
            self.scores().iter().map(|s| s.to_string()).collect::<Vec<_>>().join(","),
            self.phase.as_str()
        );
        let mut snap = SaveSnapshot::new(save_id, GAME_ID, GAME_VERSION, STATE_VERSION, payload, now_ms)
            .map_err(|e| e.to_string())?;
        snap.variant = "4p-bots".to_string();
        snap.validate().map_err(|e| e.to_string())?;
        Ok(snap)
    }

    /// 狀態投影 JSON：只露人類手牌與公開資訊，蓋牌未揭曉不外洩。
    pub fn projection_json(&self) -> String {
        let players: Vec<String> = self
            .players
            .iter()
            .enumerate()
            .map(|(seat, p)| {
                let hand = if seat == 0 {
                    format!(
                        "[{}]",
                        p.hand.cards().iter().map(|c| c.to_string()).collect::<Vec<_>>().join(",")
                    )
                } else {
                    "null".to_string()
                };
                format!(
                    "{{\"seat\":{seat},\"name\":\"{}\",\"score\":{},\"active\":{},\"hand_count\":{},\"hand\":{hand}}}",
                    seat_name(seat),
                    p.score,
                    p.active,
                    p.hand.len()
                )
            })
            .collect();
        let hidden = if self.revealed || self.phase == Phase::Finished {
            format!("[{},{}]", self.hidden[0], self.hidden[1])
        } else {
            "null".to_string()
        };
        let log: Vec<String> = self
            .log
            .iter()
            .rev()
            .take(14)
            .map(|l| format!("\"{}\"", l.replace('\\', "\\\\").replace('"', "\\\"")))
            .collect();
        format!(
            "{{\"game_id\":\"{GAME_ID}\",\"version\":\"{GAME_VERSION}\",\"phase\":\"{}\",\"round\":{},\"current\":{},\"must_guess\":{},\"hidden\":{hidden},\"winner\":{},\"players\":[{}],\"log\":[{}]}}",
            self.phase.as_str(),
            self.round,
            self.current,
            self.phase == Phase::Turn && self.current == 0 && self.active_count() == 1,
            self.winner.map(|w| w.to_string()).unwrap_or_else(|| "null".to_string()),
            players.join(","),
            log.join(",")
        )
    }
}

pub fn seat_name(seat: usize) -> String {
    if seat == 0 {
        "你".to_string()
    } else {
        format!("Bot {seat}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(seed: u64) -> HerbalismGame {
        HerbalismGame::new(seed, format!("hb-{seed}"), "local", "Player", Some(1_767_000_000_000))
    }

    #[test]
    fn deal_is_14_cards_2_hidden_3_each() {
        let g = game(42);
        let total: usize = g.players.iter().map(|p| p.hand.len()).sum();
        assert_eq!(total, 12);
        assert!(g.players.iter().all(|p| p.hand.len() == 3));
        let mut counts = [0usize; 4];
        for p in &g.players {
            for &c in p.hand.cards() {
                counts[c] += 1;
            }
        }
        for &c in &g.hidden {
            counts[c] += 1;
        }
        assert_eq!(counts, COLOR_TOTALS);
    }

    #[test]
    fn ask_modes_move_cards_honestly() {
        let mut g = game(7);
        // 佈置已知手牌：seat0 紅，seat1 黃黃綠，蓋牌藍藍，其餘隨意補齊總數不重要。
        g.players[0].hand = Hand::new();
        g.players[0].hand.add(0);
        g.players[1].hand = Hand::new();
        for c in [1, 1, 2] {
            g.players[1].hand.add(c);
        }
        g.current = 0;
        g.phase = Phase::Turn;
        // 方式一：問黃/綠各一張 → 得黃、綠各一
        g.apply_raw(Command::Ask { seat: 0, colors: [1, 2], target: 1, mode: 0, pick: 0 }).unwrap();
        assert_eq!(g.players[0].hand.len(), 3);
        assert_eq!(g.players[1].hand.len(), 1);
        assert_eq!(g.phase, Phase::PostQuestion);
        g.apply_raw(Command::Predict { seat: 0, color: Some(3) }).unwrap();
        // 方式二：seat1 問 seat0 黃色全部
        g.current = 1;
        g.phase = Phase::Turn;
        let yellows = g.players[0].hand.cards().iter().filter(|&&c| c == 1).count();
        g.apply_raw(Command::Ask { seat: 1, colors: [1, 3], target: 0, mode: 1, pick: 0 }).unwrap();
        assert_eq!(g.players[0].hand.cards().iter().filter(|&&c| c == 1).count(), 0);
        assert!(yellows >= 1);
        g.apply_raw(Command::Predict { seat: 1, color: None }).unwrap();
        // 方式三：seat0 給紅要黃全部（seat1 有黃）
        g.current = 0;
        g.phase = Phase::Turn;
        g.apply_raw(Command::Ask { seat: 0, colors: [0, 1], target: 1, mode: 2, pick: 0 }).unwrap();
        assert!(g.players[1].hand.cards().contains(&0));
        assert_eq!(g.players[1].hand.cards().iter().filter(|&&c| c == 1).count(), 0);
    }

    #[test]
    fn ask_none_and_exited_target_allowed() {
        let mut g = game(9);
        g.players[1].hand = Hand::new();
        g.players[1].hand.add(3);
        g.players[1].active = false;
        g.current = 0;
        g.phase = Phase::Turn;
        g.apply_raw(Command::Ask { seat: 0, colors: [0, 1], target: 1, mode: 0, pick: 0 }).unwrap();
        assert!(g.log.last().unwrap().contains("沒有"));
    }

    #[test]
    fn guess_correct_scores_and_predictions_settle() {
        let mut g = game(11);
        g.hidden = [0, 3];
        g.predictions = vec![(0, 0), (1, 1)];
        g.players[1].score = 0;
        g.current = 0;
        g.phase = Phase::Turn;
        g.apply_raw(Command::Guess { seat: 0, colors: [3, 0] }).unwrap(); // 順序無關
        assert_eq!(g.phase, Phase::FollowGuess);
        g.apply_raw(Command::Follow { seat: 1, follow: true }).unwrap();
        g.apply_raw(Command::Follow { seat: 2, follow: false }).unwrap();
        g.apply_raw(Command::Follow { seat: 3, follow: false }).unwrap();
        assert_eq!(g.phase, Phase::RoundEnd);
        assert_eq!(g.players[0].score, 3 + 1); // 猜對+3 預測紅中+1
        assert_eq!(g.players[1].score, 0); // 跟對+1 預測黃錯-1 = 0
        assert!(g.revealed);
    }

    #[test]
    fn guess_wrong_eliminates_guesser_and_followers_floor_zero() {
        let mut g = game(13);
        g.hidden = [0, 0];
        g.players[1].score = 0;
        g.current = 0;
        g.phase = Phase::Turn;
        g.apply_raw(Command::Guess { seat: 0, colors: [1, 2] }).unwrap();
        g.apply_raw(Command::Follow { seat: 1, follow: true }).unwrap();
        g.apply_raw(Command::Follow { seat: 2, follow: false }).unwrap();
        g.apply_raw(Command::Follow { seat: 3, follow: false }).unwrap();
        assert!(!g.players[0].active && !g.players[1].active);
        assert_eq!(g.players[1].score, 0);
        assert_eq!(g.phase, Phase::Turn);
        assert_eq!(g.current, 2);
        assert!(!g.revealed);
    }

    #[test]
    fn last_active_must_guess() {
        let mut g = game(15);
        for s in 1..4 {
            g.players[s].active = false;
        }
        g.current = 0;
        g.phase = Phase::Turn;
        assert_eq!(
            g.apply_raw(Command::Ask { seat: 0, colors: [0, 1], target: 1, mode: 0, pick: 0 }),
            Err(MoveError::MustGuess)
        );
    }

    #[test]
    fn full_bot_game_reaches_seven_and_record_validates() {
        let mut g = game(2026);
        g.play_out_with_bots();
        assert_eq!(g.phase, Phase::Finished);
        let winner = g.winner.unwrap();
        assert!(g.players[winner].score >= WIN_SCORE);
        let record = g.finish_record(Some(1_767_000_600_000)).unwrap();
        assert_eq!(record.game_id, "herbalism");
        record.validate().unwrap();
        let back = GameRecord::from_json(&record.to_json()).unwrap();
        assert_eq!(back, record);
        let snap = g.save_snapshot("hb-autosave", Some(1_767_000_600_000)).unwrap();
        snap.validate().unwrap();
        assert_eq!(snap.game_id, "herbalism");
    }

    #[test]
    fn projection_hides_hidden_and_bot_hands() {
        let g = game(21);
        let json = g.projection_json();
        assert!(json.contains("\"hidden\":null") || g.revealed);
        assert!(json.contains("\"hand\":null"));
    }
}
