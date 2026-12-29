//! 演化論：物種起源 遊戲核心（四層架構的遊戲層，獨立於本草）。
//!
//! 原 app 內 `/lobby/evolution` 無獨立 repo；四層化先拆為獨立遊戲層：
//! 自有 game_id／記錄／存檔／上傳佇列。規則依原 repo
//! `docs/演化論/GAME_RULES_EVOLUTION.md` v1.2 純文字閱讀從零翻寫：
//! 84 張雙面卡、演化／食物供給／進食／滅絕抽牌四階段、19 種性狀、
//! 牌庫抽完最後一回合計分。單人＋2 Bot 補位（3 人局）。
//! 84 張官方逐卡配對規則文件未列，本批以確定性 staging 牌組組牌，
//! 不宣稱官方配牌。亂數走 boardgame-core re-export 的引擎 `Rng`；
//! 記錄走 core `GameSession/GameRecord`；存檔走 core `SaveSnapshot`。

use boardgame_core::save::SaveSnapshot;
use boardgame_core::session::{
    GameRecord, GameResult, GameSession, Outcome, PlayerRef, PlayerScore,
};
use boardgame_core::{Deck, Die, Rng};

pub const GAME_ID: &str = "evolution";
pub const GAME_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const STATE_VERSION: u32 = 1;
pub const PLAYERS: usize = 3;
pub const DECK_SIZE: usize = 84;

// 性狀 id
pub const T_CARNIVORE: u8 = 0;
pub const T_SCAVENGER: u8 = 1;
pub const T_SHARP_EYE: u8 = 2;
pub const T_CAMOUFLAGE: u8 = 3;
pub const T_BURROWING: u8 = 4;
pub const T_VENOM: u8 = 5;
pub const T_AQUATIC: u8 = 6;
pub const T_AGILITY: u8 = 7;
pub const T_GIANT: u8 = 8;
pub const T_TAIL_LOSS: u8 = 9;
pub const T_MIMICRY: u8 = 10;
pub const T_FAT: u8 = 11;
pub const T_HIBERNATION: u8 = 12;
pub const T_PARASITE: u8 = 13;
pub const T_PIRACY: u8 = 14;
pub const T_COMMUNICATION: u8 = 15;
pub const T_COOPERATION: u8 = 16;
pub const T_SYMBIOSIS: u8 = 17;
pub const T_TRAMPLING: u8 = 18;
pub const TRAIT_COUNT: u8 = 19;
pub const TRAIT_ZH: [&str; 19] = [
    "肉食", "腐食", "銳目", "偽裝", "穴居", "毒液", "水生", "敏捷", "巨化", "斷尾",
    "擬態", "脂肪組織", "冬眠", "寄生蟲", "掠奪", "溝通", "合作", "共生", "踐踏",
];
pub const TRAIT_EN: [&str; 19] = [
    "carnivore", "scavenger", "sharp_eye", "camouflage", "burrowing", "venom", "aquatic",
    "agility", "giant", "tail_loss", "mimicry", "fat", "hibernation", "parasite", "piracy",
    "communication", "cooperation", "symbiosis", "trampling",
];
/// 性狀食量加成（同時是計分額外分）。
pub fn trait_food_bonus(t: u8) -> u8 {
    match t {
        T_CARNIVORE | T_GIANT => 1,
        T_PARASITE => 2,
        _ => 0,
    }
}
fn is_pair_trait(t: u8) -> bool {
    matches!(t, T_COMMUNICATION | T_COOPERATION | T_SYMBIOSIS)
}

/// 雙面卡：性狀面 1–2 種性狀，背面是生物。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Card {
    pub traits: [Option<u8>; 2],
}

fn build_deck() -> Vec<Card> {
    (0..DECK_SIZE)
        .map(|i| {
            let a = (i % TRAIT_COUNT as usize) as u8;
            let b = if i % 3 == 0 {
                None
            } else {
                let mut v = ((i * 7 + 3) % TRAIT_COUNT as usize) as u8;
                if v == a {
                    v = (v + 1) % TRAIT_COUNT;
                }
                Some(v)
            };
            Card { traits: [Some(a), b] }
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Evolution,
    Feeding,
    Finished,
}
impl Phase {
    pub fn as_str(&self) -> &'static str {
        match self {
            Phase::Evolution => "evolution",
            Phase::Feeding => "feeding",
            Phase::Finished => "finished",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    CreateSpecies { seat: usize, card: usize },
    /// choice=用卡上第幾個性狀；pair 性狀 partner=自己另一隻生物；
    /// 寄生蟲 target_seat=對手。共生時 target_species=代表動物。
    AddTrait {
        seat: usize,
        card: usize,
        choice: usize,
        target_seat: usize,
        target_species: usize,
        partner: Option<usize>,
    },
    Pass { seat: usize },
    Feed { seat: usize, species: usize },
    Attack { seat: usize, species: usize, target_seat: usize, target_species: usize },
    /// action: 0=冬眠 1=燃燒脂肪 2=掠奪(target) 3=踐踏
    UseTrait {
        seat: usize,
        species: usize,
        action: u8,
        target_seat: usize,
        target_species: usize,
    },
}
impl Command {
    fn seat(&self) -> usize {
        match *self {
            Command::CreateSpecies { seat, .. }
            | Command::AddTrait { seat, .. }
            | Command::Pass { seat }
            | Command::Feed { seat, .. }
            | Command::Attack { seat, .. }
            | Command::UseTrait { seat, .. } => seat,
        }
    }
    fn kind(&self) -> &'static str {
        match self {
            Command::CreateSpecies { .. } => "create_species",
            Command::AddTrait { .. } => "add_trait",
            Command::Pass { .. } => "pass",
            Command::Feed { .. } => "feed",
            Command::Attack { .. } => "attack",
            Command::UseTrait { .. } => "use_trait",
        }
    }
    fn payload(&self) -> String {
        format!("{:?}", self).replace('"', "'")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveError {
    GameOver,
    WrongPhase,
    NotYourTurn,
    BadCard,
    BadSpecies,
    DuplicateTrait,
    TraitConflict,
    BadTarget,
    NoFood,
    AlreadyFed,
    CannotAttack,
    TraitNotPresent,
    FinalRoundNoHibernation,
}

#[derive(Debug, Clone, Default)]
struct Species {
    traits: Vec<u8>,
    food: u8,
    fat: u8,
    hibernating: bool,
    poisoned: bool,
    attacked: bool,
    piracy_used: bool,
    mimicry_used: bool,
}
impl Species {
    fn has(&self, t: u8) -> bool {
        self.traits.contains(&t)
    }
    fn need(&self) -> u8 {
        1 + self.traits.iter().map(|&t| trait_food_bonus(t)).sum::<u8>()
    }
    fn fed(&self) -> bool {
        self.hibernating || self.food >= self.need()
    }
    fn fat_capacity(&self) -> u8 {
        self.traits.iter().filter(|&&t| t == T_FAT).count() as u8
    }
}

#[derive(Debug, Clone, Copy)]
struct Link {
    a: usize,
    b: usize,
    kind: u8,
    /// 共生：代表動物（a 為代表、b 為被保護者）；其他互動性狀無方向。
    repr_is_a: bool,
}

#[derive(Debug, Clone, Default)]
struct Player {
    hand: Vec<Card>,
    species: Vec<Species>,
    links: Vec<Link>,
    discard: usize,
}

pub struct EvolutionGame {
    rng: Rng,
    seed: u64,
    deck: Deck<Card>,
    players: Vec<Player>,
    phase: Phase,
    current: usize,
    starter: usize,
    round: u32,
    pool: u8,
    consecutive_passes: usize,
    final_round: bool,
    winner: Option<usize>,
    final_scores: Vec<i64>,
    log: Vec<String>,
    session: GameSession,
}

fn rng_from_seed(seed: u64) -> Rng {
    Rng::new((seed ^ (seed >> 32)) as u32)
}

/// 食物供給骰：2人 1d+2、3人 2d、4人 2d+2。回傳食物數。
pub fn food_for_players(players: usize, dice: &[u32]) -> u8 {
    let sum: u32 = dice.iter().map(|d| d + 1).sum();
    (match players {
        2 => sum + 2,
        4 => sum + 2,
        _ => sum,
    }) as u8
}

impl EvolutionGame {
    pub fn new(
        seed: u64,
        session_id: impl Into<String>,
        player_id: impl Into<String>,
        display_name: impl Into<String>,
        started_at_ms: Option<u64>,
    ) -> Self {
        let mut players_ref = vec![PlayerRef::new(0, player_id, display_name)];
        for seat in 1..PLAYERS {
            players_ref.push(PlayerRef::new(seat as u32, format!("bot-{seat}"), format!("Bot {seat}")));
        }
        let session = GameSession::new(
            session_id, GAME_ID, GAME_VERSION, "3p-bots", seed, players_ref, started_at_ms,
        )
        .expect("valid session");
        let mut rng = rng_from_seed(seed);
        let mut deck = Deck::shuffled(build_deck(), &mut rng);
        let mut players: Vec<Player> = (0..PLAYERS).map(|_| Player::default()).collect();
        for p in &mut players {
            p.hand = deck.draw_n(6);
        }
        let mut game = Self {
            rng,
            seed,
            deck,
            players,
            phase: Phase::Evolution,
            current: 0,
            starter: 0,
            round: 1,
            pool: 0,
            consecutive_passes: 0,
            final_round: false,
            winner: None,
            final_scores: Vec::new(),
            log: vec!["第 1 回合演化階段，每人 6 張手牌".to_string()],
            session,
        };
        game.run_bots();
        game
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
        if self.final_scores.is_empty() {
            (0..PLAYERS).map(|s| self.score_of(s)).collect()
        } else {
            self.final_scores.clone()
        }
    }

    fn score_of(&self, seat: usize) -> i64 {
        let p = &self.players[seat];
        let mut score = (p.species.len() * 2) as i64;
        for sp in &p.species {
            for &t in &sp.traits {
                score += 1 + trait_food_bonus(t) as i64;
            }
        }
        score += p.links.len() as i64;
        score
    }

    pub fn apply(&mut self, cmd: Command) -> Result<(), MoveError> {
        self.apply_raw(cmd)?;
        self.run_bots();
        Ok(())
    }

    fn record(&mut self, cmd: Command) {
        let _ = self.session.record_action(Some(cmd.seat() as u32), cmd.kind(), cmd.payload());
    }

    fn expect(&self, seat: usize, phase: Phase) -> Result<(), MoveError> {
        if self.phase == Phase::Finished {
            return Err(MoveError::GameOver);
        }
        if self.phase != phase {
            return Err(MoveError::WrongPhase);
        }
        if seat != self.current {
            return Err(MoveError::NotYourTurn);
        }
        Ok(())
    }

    fn apply_raw(&mut self, cmd: Command) -> Result<(), MoveError> {
        match cmd {
            Command::CreateSpecies { seat, card } => {
                self.expect(seat, Phase::Evolution)?;
                if card >= self.players[seat].hand.len() {
                    return Err(MoveError::BadCard);
                }
                self.record(cmd);
                self.players[seat].hand.remove(card);
                self.players[seat].species.push(Species::default());
                self.log.push(format!("{} 創造一隻生物（共 {} 隻）", seat_name(seat), self.players[seat].species.len()));
                self.next_turn(false);
                Ok(())
            }
            Command::AddTrait { seat, card, choice, target_seat, target_species, partner } => {
                self.expect(seat, Phase::Evolution)?;
                let hand = &self.players[seat].hand;
                if card >= hand.len() || choice > 1 {
                    return Err(MoveError::BadCard);
                }
                let tr = hand[card].traits[choice].ok_or(MoveError::BadCard)?;
                self.validate_add_trait(seat, tr, target_seat, target_species, partner)?;
                self.record(cmd);
                self.players[seat].hand.remove(card);
                if is_pair_trait(tr) {
                    self.players[seat].links.push(Link {
                        a: target_species,
                        b: partner.unwrap(),
                        kind: tr,
                        repr_is_a: true,
                    });
                } else {
                    self.players[target_seat].species[target_species].traits.push(tr);
                }
                self.log.push(format!("{} 賦予性狀「{}」", seat_name(seat), TRAIT_ZH[tr as usize]));
                self.next_turn(false);
                Ok(())
            }
            Command::Pass { seat } => {
                if self.phase == Phase::Finished {
                    return Err(MoveError::GameOver);
                }
                if seat != self.current {
                    return Err(MoveError::NotYourTurn);
                }
                self.record(cmd);
                self.next_turn(true);
                Ok(())
            }
            Command::Feed { seat, species } => {
                self.expect(seat, Phase::Feeding)?;
                self.validate_feed(seat, species)?;
                self.record(cmd);
                self.pool -= 1;
                self.gain_food(seat, species, true);
                self.log.push(format!("{} 的生物 {} 進食（中央剩 {}）", seat_name(seat), species + 1, self.pool));
                self.next_turn(false);
                Ok(())
            }
            Command::Attack { seat, species, target_seat, target_species } => {
                self.expect(seat, Phase::Feeding)?;
                if !self.can_attack(seat, species, target_seat, target_species) {
                    return Err(MoveError::CannotAttack);
                }
                self.record(cmd);
                self.resolve_attack(seat, species, target_seat, target_species);
                self.next_turn(false);
                Ok(())
            }
            Command::UseTrait { seat, species, action, target_seat, target_species } => {
                self.expect(seat, Phase::Feeding)?;
                self.validate_use_trait(seat, species, action, target_seat, target_species)?;
                self.record(cmd);
                match action {
                    0 => {
                        self.players[seat].species[species].hibernating = true;
                        self.log.push(format!("{} 的生物 {} 冬眠，視為吃飽", seat_name(seat), species + 1));
                    }
                    1 => {
                        let sp = &mut self.players[seat].species[species];
                        sp.fat -= 1;
                        sp.food += 1;
                        self.log.push(format!("{} 燃燒脂肪餵生物 {}", seat_name(seat), species + 1));
                    }
                    2 => {
                        self.players[target_seat].species[target_species].food -= 1;
                        self.players[seat].species[species].piracy_used = true;
                        self.gain_food(seat, species, false);
                        self.log.push(format!("{} 掠奪 {} 生物 {} 的食物", seat_name(seat), seat_name(target_seat), target_species + 1));
                    }
                    _ => {
                        self.pool -= 1;
                        self.log.push(format!("{} 踐踏移除中央 1 食物（剩 {}）", seat_name(seat), self.pool));
                    }
                }
                self.next_turn(false);
                Ok(())
            }
        }
    }

    fn validate_add_trait(
        &self,
        seat: usize,
        tr: u8,
        target_seat: usize,
        target_species: usize,
        partner: Option<usize>,
    ) -> Result<(), MoveError> {
        if tr == T_PARASITE {
            if target_seat == seat || target_seat >= PLAYERS {
                return Err(MoveError::BadTarget);
            }
            let sp = self.players[target_seat].species.get(target_species).ok_or(MoveError::BadSpecies)?;
            if sp.has(T_PARASITE) {
                return Err(MoveError::DuplicateTrait);
            }
            return Ok(());
        }
        if target_seat != seat {
            return Err(MoveError::BadTarget);
        }
        let sp = self.players[seat].species.get(target_species).ok_or(MoveError::BadSpecies)?;
        if is_pair_trait(tr) {
            let partner = partner.ok_or(MoveError::BadTarget)?;
            if partner == target_species || partner >= self.players[seat].species.len() {
                return Err(MoveError::BadTarget);
            }
            let dup = self.players[seat].links.iter().any(|l| {
                l.kind == tr
                    && ((l.a == target_species && l.b == partner)
                        || (l.a == partner && l.b == target_species))
            });
            if dup {
                return Err(MoveError::DuplicateTrait);
            }
            return Ok(());
        }
        if sp.has(tr) {
            return Err(MoveError::DuplicateTrait);
        }
        if (tr == T_CARNIVORE && sp.has(T_SCAVENGER)) || (tr == T_SCAVENGER && sp.has(T_CARNIVORE)) {
            return Err(MoveError::TraitConflict);
        }
        Ok(())
    }

    fn symbiosis_blocked(&self, seat: usize, species: usize) -> bool {
        self.players[seat].links.iter().any(|l| {
            l.kind == T_SYMBIOSIS
                && l.b == species
                && !self.players[seat].species[l.a].fed()
        })
    }

    fn validate_feed(&self, seat: usize, species: usize) -> Result<(), MoveError> {
        let sp = self.players[seat].species.get(species).ok_or(MoveError::BadSpecies)?;
        if sp.has(T_CARNIVORE) {
            return Err(MoveError::CannotAttack);
        }
        if self.pool == 0 {
            return Err(MoveError::NoFood);
        }
        if sp.fed() && sp.fat >= sp.fat_capacity() {
            return Err(MoveError::AlreadyFed);
        }
        if self.symbiosis_blocked(seat, species) {
            return Err(MoveError::BadTarget);
        }
        Ok(())
    }

    /// 獲得 1 食物（red=中央紅色，觸發溝通；藍色額外食物觸發合作）。
    /// 連鎖以 visited 防止無限觸發，每隻生物每串連鎖最多觸發一次。
    fn gain_food(&mut self, seat: usize, species: usize, red: bool) {
        let mut visited = vec![species];
        self.gain_food_inner(seat, species, red, &mut visited);
    }

    fn gain_food_inner(&mut self, seat: usize, species: usize, red: bool, visited: &mut Vec<usize>) {
        {
            let sp = &mut self.players[seat].species[species];
            if sp.food < sp.need() {
                sp.food += 1;
            } else if sp.fat < sp.fat_capacity() {
                sp.fat += 1;
            } else {
                return;
            }
        }
        // 溝通：拿紅色時夥伴也從中央拿紅；合作：獲得食物時夥伴得藍。
        let links: Vec<Link> = self.players[seat].links.clone();
        for link in links {
            let partner = if link.a == species {
                link.b
            } else if link.b == species {
                link.a
            } else {
                continue;
            };
            if visited.contains(&partner) || self.symbiosis_blocked(seat, partner) {
                continue;
            }
            match link.kind {
                T_COMMUNICATION if red && self.pool > 0 => {
                    let p = &self.players[seat].species[partner];
                    if !p.has(T_CARNIVORE) && (!p.fed() || p.fat < p.fat_capacity()) {
                        self.pool -= 1;
                        visited.push(partner);
                        self.gain_food_inner(seat, partner, true, visited);
                    }
                }
                T_COOPERATION => {
                    let p = &self.players[seat].species[partner];
                    if !p.fed() || p.fat < p.fat_capacity() {
                        visited.push(partner);
                        self.gain_food_inner(seat, partner, false, visited);
                    }
                }
                _ => {}
            }
        }
    }

    fn can_attack(&self, seat: usize, species: usize, target_seat: usize, target_species: usize) -> bool {
        if target_seat >= PLAYERS || (seat == target_seat && species == target_species) {
            return false;
        }
        let Some(attacker) = self.players[seat].species.get(species) else { return false };
        let Some(defender) = self.players[target_seat].species.get(target_species) else { return false };
        if !attacker.has(T_CARNIVORE) || attacker.attacked {
            return false;
        }
        if attacker.fed() && attacker.fat >= attacker.fat_capacity() {
            return false;
        }
        if defender.has(T_CAMOUFLAGE) && !attacker.has(T_SHARP_EYE) {
            return false;
        }
        if attacker.has(T_AQUATIC) != defender.has(T_AQUATIC) {
            return false;
        }
        if defender.has(T_GIANT) && !attacker.has(T_GIANT) {
            return false;
        }
        if defender.has(T_BURROWING) && defender.fed() {
            return false;
        }
        // 共生被保護者不可被攻擊，只能攻擊代表動物。
        if self.players[target_seat]
            .links
            .iter()
            .any(|l| l.kind == T_SYMBIOSIS && l.b == target_species)
        {
            return false;
        }
        true
    }

    fn resolve_attack(&mut self, seat: usize, species: usize, target_seat: usize, target_species: usize) {
        self.players[seat].species[species].attacked = true;
        let mut target_species = target_species;
        // 擬態：轉移給自己另一隻可被獵食的生物（每進食階段一次）。
        {
            let defender = &self.players[target_seat].species[target_species];
            if defender.has(T_MIMICRY) && !defender.mimicry_used {
                let alt = (0..self.players[target_seat].species.len()).find(|&i| {
                    i != target_species && self.can_attack(seat, species, target_seat, i)
                });
                if let Some(alt) = alt {
                    self.players[target_seat].species[target_species].mimicry_used = true;
                    self.log.push(format!("{} 的生物 {} 擬態轉移攻擊", seat_name(target_seat), target_species + 1));
                    target_species = alt;
                }
            }
        }
        // 敏捷：擲 4–6 逃脫。
        if self.players[target_seat].species[target_species].has(T_AGILITY) {
            let roll = Die::D6.roll(&mut self.rng) + 1;
            if roll >= 4 {
                self.log.push(format!("{} 的生物 {} 敏捷擲出 {roll} 逃脫", seat_name(target_seat), target_species + 1));
                return;
            }
        }
        // 斷尾：棄 1 性狀卡取消攻擊，攻擊者得 1 藍。
        if self.players[target_seat].species[target_species].has(T_TAIL_LOSS) {
            let sp = &mut self.players[target_seat].species[target_species];
            let pos = sp.traits.iter().position(|&t| t != T_TAIL_LOSS).unwrap_or(0);
            let dropped = sp.traits.remove(pos);
            self.players[target_seat].discard += 1;
            self.log.push(format!(
                "{} 的生物 {} 斷尾棄「{}」取消攻擊",
                seat_name(target_seat),
                target_species + 1,
                TRAIT_ZH[dropped as usize]
            ));
            self.gain_food(seat, species, false);
            return;
        }
        let venom = self.players[target_seat].species[target_species].has(T_VENOM);
        self.kill_species(target_seat, target_species);
        self.log.push(format!("{} 的肉食生物獵殺 {} 的生物 {}", seat_name(seat), seat_name(target_seat), target_species + 1));
        if venom {
            self.players[seat].species[species].poisoned = true;
            self.log.push("毒液發作，攻擊者將在滅絕階段死亡".to_string());
        }
        // 攻擊者得 2 藍色食物（受食量／脂肪上限）。
        self.gain_food(seat, species, false);
        self.gain_food(seat, species, false);
        // 腐食：自攻擊者擁有者順位起，每位玩家一隻腐食生物得 1 藍。
        for i in 0..PLAYERS {
            let s = (seat + i) % PLAYERS;
            if let Some(idx) = self.players[s]
                .species
                .iter()
                .position(|sp| sp.has(T_SCAVENGER) && !sp.fed())
            {
                self.gain_food(s, idx, false);
            }
        }
    }

    fn kill_species(&mut self, seat: usize, idx: usize) {
        let sp = self.players[seat].species.remove(idx);
        let mut discarded = 1 + sp.traits.len();
        let before = self.players[seat].links.len();
        self.players[seat].links.retain(|l| l.a != idx && l.b != idx);
        discarded += before - self.players[seat].links.len();
        for link in &mut self.players[seat].links {
            if link.a > idx {
                link.a -= 1;
            }
            if link.b > idx {
                link.b -= 1;
            }
        }
        self.players[seat].discard += discarded;
    }

    fn validate_use_trait(
        &self,
        seat: usize,
        species: usize,
        action: u8,
        target_seat: usize,
        target_species: usize,
    ) -> Result<(), MoveError> {
        let sp = self.players[seat].species.get(species).ok_or(MoveError::BadSpecies)?;
        match action {
            0 => {
                if !sp.has(T_HIBERNATION) || sp.hibernating {
                    return Err(MoveError::TraitNotPresent);
                }
                if self.final_round {
                    return Err(MoveError::FinalRoundNoHibernation);
                }
                Ok(())
            }
            1 => {
                if sp.fat == 0 || sp.fed() {
                    return Err(MoveError::TraitNotPresent);
                }
                Ok(())
            }
            2 => {
                if !sp.has(T_PIRACY) || sp.piracy_used || sp.fed() {
                    return Err(MoveError::TraitNotPresent);
                }
                let target = self
                    .players
                    .get(target_seat)
                    .and_then(|p| p.species.get(target_species))
                    .ok_or(MoveError::BadSpecies)?;
                if target.food == 0 || target.fed() || (target_seat == seat && target_species == species) {
                    return Err(MoveError::BadTarget);
                }
                Ok(())
            }
            3 => {
                if !sp.has(T_TRAMPLING) {
                    return Err(MoveError::TraitNotPresent);
                }
                if self.pool == 0 {
                    return Err(MoveError::NoFood);
                }
                Ok(())
            }
            _ => Err(MoveError::BadTarget),
        }
    }

    fn next_turn(&mut self, passed: bool) {
        if passed {
            self.consecutive_passes += 1;
        } else {
            self.consecutive_passes = 0;
        }
        if self.consecutive_passes >= PLAYERS {
            self.consecutive_passes = 0;
            match self.phase {
                Phase::Evolution => self.start_feeding(),
                Phase::Feeding => self.extinction_and_draw(),
                Phase::Finished => {}
            }
            return;
        }
        self.current = (self.current + 1) % PLAYERS;
    }

    fn start_feeding(&mut self) {
        let dice_count = if PLAYERS == 2 { 1 } else { 2 };
        let dice = Die::D6.roll_n(&mut self.rng, dice_count);
        self.pool = food_for_players(PLAYERS, &dice);
        self.phase = Phase::Feeding;
        self.current = self.starter;
        self.log.push(format!("食物供給：擲骰 {:?}，中央 {} 食物，進食階段開始", dice.iter().map(|d| d + 1).collect::<Vec<_>>(), self.pool));
    }

    fn extinction_and_draw(&mut self) {
        // 滅絕：中毒或未吃飽（冬眠視為吃飽）。
        for seat in 0..PLAYERS {
            let mut i = 0;
            while i < self.players[seat].species.len() {
                let sp = &self.players[seat].species[i];
                if sp.poisoned || !sp.fed() {
                    self.log.push(format!("{} 的生物 {} 滅絕", seat_name(seat), i + 1));
                    self.kill_species(seat, i);
                } else {
                    i += 1;
                }
            }
            for sp in &mut self.players[seat].species {
                sp.food = 0;
                sp.hibernating = false;
                sp.poisoned = false;
                sp.attacked = false;
                sp.piracy_used = false;
                sp.mimicry_used = false;
                // 黃色脂肪標記保留。
            }
        }
        self.pool = 0;
        if self.final_round {
            self.finish_game();
            return;
        }
        // 抽牌：存活生物數 +2；無生物且無手牌補 6。
        for seat in 0..PLAYERS {
            let n = if self.players[seat].species.is_empty() && self.players[seat].hand.is_empty() {
                6
            } else {
                self.players[seat].species.len() + 2
            };
            let drawn = self.deck.draw_n(n);
            self.players[seat].hand.extend(drawn);
        }
        if self.deck.is_empty() {
            self.final_round = true;
            self.log.push("牌庫抽完，下一回合為最後一回合".to_string());
        }
        self.round += 1;
        self.starter = (self.starter + 1) % PLAYERS;
        self.current = self.starter;
        self.phase = Phase::Evolution;
        self.log.push(format!("第 {} 回合演化階段，{} 先行", self.round, seat_name(self.starter)));
    }

    fn finish_game(&mut self) {
        self.final_scores = (0..PLAYERS).map(|s| self.score_of(s)).collect();
        self.winner = (0..PLAYERS).max_by_key(|&s| (self.final_scores[s], self.players[s].discard));
        self.phase = Phase::Finished;
        self.log.push(format!(
            "遊戲結束，{} 獲勝（分數 {:?}）",
            seat_name(self.winner.unwrap()),
            self.final_scores
        ));
    }

    // ---- Bot ----

    fn run_bots(&mut self) {
        for _ in 0..4000 {
            if self.phase == Phase::Finished || self.current == 0 {
                break;
            }
            let cmd = self.bot_command(self.current);
            if self.apply_raw(cmd).is_err() {
                // Bot 命令被拒就跳過，避免卡死。
                if self.apply_raw(Command::Pass { seat: self.current }).is_err() {
                    break;
                }
            }
        }
    }

    fn bot_command(&self, seat: usize) -> Command {
        match self.phase {
            Phase::Evolution => self.bot_evolution(seat),
            Phase::Feeding => self.bot_feeding(seat),
            Phase::Finished => Command::Pass { seat },
        }
    }

    fn bot_evolution(&self, seat: usize) -> Command {
        let p = &self.players[seat];
        if p.hand.is_empty() {
            return Command::Pass { seat };
        }
        if p.species.is_empty() {
            return Command::CreateSpecies { seat, card: 0 };
        }
        if p.hand.len() <= 1 {
            return Command::Pass { seat };
        }
        // 找一張可合法賦予的性狀。
        for (card, c) in p.hand.iter().enumerate() {
            for choice in 0..2 {
                let Some(tr) = c.traits[choice] else { continue };
                if tr == T_PARASITE {
                    for ts in 0..PLAYERS {
                        if ts == seat {
                            continue;
                        }
                        for tsp in 0..self.players[ts].species.len() {
                            if self.validate_add_trait(seat, tr, ts, tsp, None).is_ok() {
                                return Command::AddTrait {
                                    seat, card, choice, target_seat: ts, target_species: tsp, partner: None,
                                };
                            }
                        }
                    }
                } else if is_pair_trait(tr) {
                    if p.species.len() >= 2
                        && self.validate_add_trait(seat, tr, seat, 0, Some(1)).is_ok()
                    {
                        return Command::AddTrait {
                            seat, card, choice, target_seat: seat, target_species: 0, partner: Some(1),
                        };
                    }
                } else {
                    for tsp in 0..p.species.len() {
                        if self.validate_add_trait(seat, tr, seat, tsp, None).is_ok() {
                            return Command::AddTrait {
                                seat, card, choice, target_seat: seat, target_species: tsp, partner: None,
                            };
                        }
                    }
                }
            }
        }
        if p.species.len() < 3 {
            return Command::CreateSpecies { seat, card: 0 };
        }
        Command::Pass { seat }
    }

    fn bot_feeding(&self, seat: usize) -> Command {
        let p = &self.players[seat];
        for (i, sp) in p.species.iter().enumerate() {
            if sp.has(T_CARNIVORE) && !sp.attacked && !sp.fed() {
                for ts in 0..PLAYERS {
                    for tsp in 0..self.players[ts].species.len() {
                        if self.can_attack(seat, i, ts, tsp) {
                            return Command::Attack { seat, species: i, target_seat: ts, target_species: tsp };
                        }
                    }
                }
            }
        }
        for i in 0..p.species.len() {
            if self.validate_feed(seat, i).is_ok() && !p.species[i].fed() {
                return Command::Feed { seat, species: i };
            }
        }
        for (i, sp) in p.species.iter().enumerate() {
            if !sp.fed() && sp.fat > 0 {
                return Command::UseTrait { seat, species: i, action: 1, target_seat: seat, target_species: i };
            }
            if !sp.fed() && sp.has(T_HIBERNATION) && !sp.hibernating && !self.final_round && self.pool == 0 {
                return Command::UseTrait { seat, species: i, action: 0, target_seat: seat, target_species: i };
            }
        }
        Command::Pass { seat }
    }

    /// 全 Bot 自走一整場（測試用）。
    pub fn play_out_with_bots(&mut self) {
        for _ in 0..20000 {
            if self.phase == Phase::Finished {
                break;
            }
            let cmd = self.bot_command(self.current);
            if self.apply_raw(cmd).is_err()
                && self.apply_raw(Command::Pass { seat: self.current }).is_err()
            {
                break;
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
                .scores()
                .iter()
                .enumerate()
                .map(|(seat, &score)| PlayerScore { seat: seat as u32, score })
                .collect();
            result.reason = if finished {
                format!("final_scoring rounds={}", self.round)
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
            "{{\"seed\":{},\"round\":{},\"phase\":\"{}\",\"deck\":{}}}",
            self.seed,
            self.round,
            self.phase.as_str(),
            self.deck.len()
        );
        let mut snap = SaveSnapshot::new(save_id, GAME_ID, GAME_VERSION, STATE_VERSION, payload, now_ms)
            .map_err(|e| e.to_string())?;
        snap.variant = "3p-bots".to_string();
        snap.validate().map_err(|e| e.to_string())?;
        Ok(snap)
    }

    pub fn projection_json(&self) -> String {
        let players: Vec<String> = self
            .players
            .iter()
            .enumerate()
            .map(|(seat, p)| {
                let species: Vec<String> = p
                    .species
                    .iter()
                    .map(|sp| {
                        format!(
                            "{{\"traits\":[{}],\"food\":{},\"need\":{},\"fat\":{},\"fed\":{},\"hibernating\":{}}}",
                            sp.traits.iter().map(|t| t.to_string()).collect::<Vec<_>>().join(","),
                            sp.food,
                            sp.need(),
                            sp.fat,
                            sp.fed(),
                            sp.hibernating
                        )
                    })
                    .collect();
                let links: Vec<String> = p
                    .links
                    .iter()
                    .map(|l| format!("{{\"a\":{},\"b\":{},\"kind\":{}}}", l.a, l.b, l.kind))
                    .collect();
                let hand = if seat == 0 {
                    let cards: Vec<String> = p
                        .hand
                        .iter()
                        .map(|c| {
                            format!(
                                "[{},{}]",
                                c.traits[0].map(|t| t.to_string()).unwrap_or_else(|| "null".into()),
                                c.traits[1].map(|t| t.to_string()).unwrap_or_else(|| "null".into())
                            )
                        })
                        .collect();
                    format!("[{}]", cards.join(","))
                } else {
                    "null".to_string()
                };
                format!(
                    "{{\"seat\":{seat},\"name\":\"{}\",\"score\":{},\"hand_count\":{},\"hand\":{hand},\"discard\":{},\"species\":[{}],\"links\":[{}]}}",
                    seat_name(seat),
                    self.score_of(seat),
                    p.hand.len(),
                    p.discard,
                    species.join(","),
                    links.join(",")
                )
            })
            .collect();
        let log: Vec<String> = self
            .log
            .iter()
            .rev()
            .take(14)
            .map(|l| format!("\"{}\"", l.replace('\\', "\\\\").replace('"', "\\\"")))
            .collect();
        format!(
            "{{\"game_id\":\"{GAME_ID}\",\"version\":\"{GAME_VERSION}\",\"phase\":\"{}\",\"round\":{},\"current\":{},\"pool\":{},\"deck\":{},\"final_round\":{},\"winner\":{},\"players\":[{}],\"log\":[{}]}}",
            self.phase.as_str(),
            self.round,
            self.current,
            self.pool,
            self.deck.len(),
            self.final_round,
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

    fn game(seed: u64) -> EvolutionGame {
        EvolutionGame::new(seed, format!("ev-{seed}"), "local", "Player", Some(1_767_000_000_000))
    }

    #[test]
    fn deck_84_and_deal_6_each() {
        assert_eq!(build_deck().len(), 84);
        let g = game(42);
        // Bot 已先演化（人類先行時 current=0，Bot 未動）；手牌＋牌庫守恆。
        let hands: usize = g.players.iter().map(|p| p.hand.len()).sum();
        let species_cards: usize = g.players.iter().map(|p| p.species.len()).sum();
        assert_eq!(hands + species_cards + g.deck.len(), 84);
    }

    #[test]
    fn food_dice_by_player_count() {
        assert_eq!(food_for_players(2, &[0]), 3); // 1+2
        assert_eq!(food_for_players(3, &[0, 5]), 7); // 1+6
        assert_eq!(food_for_players(4, &[5, 5]), 14); // 12+2
    }

    #[test]
    fn trait_rules_dup_conflict_parasite_pair() {
        let mut g = game(7);
        g.current = 0;
        g.phase = Phase::Evolution;
        g.players[0].species = vec![Species::default(), Species::default()];
        g.players[1].species = vec![Species::default()];
        g.players[0].hand = vec![
            Card { traits: [Some(T_CARNIVORE), None] },
            Card { traits: [Some(T_SCAVENGER), None] },
            Card { traits: [Some(T_CARNIVORE), None] },
            Card { traits: [Some(T_PARASITE), None] },
            Card { traits: [Some(T_COMMUNICATION), None] },
        ];
        g.apply_raw(Command::AddTrait { seat: 0, card: 0, choice: 0, target_seat: 0, target_species: 0, partner: None }).unwrap();
        g.current = 0;
        assert_eq!(
            g.apply_raw(Command::AddTrait { seat: 0, card: 0, choice: 0, target_seat: 0, target_species: 0, partner: None }),
            Err(MoveError::TraitConflict)
        );
        assert_eq!(
            g.apply_raw(Command::AddTrait { seat: 0, card: 1, choice: 0, target_seat: 0, target_species: 0, partner: None }),
            Err(MoveError::DuplicateTrait)
        );
        // 寄生蟲放對手，食量 +2
        g.apply_raw(Command::AddTrait { seat: 0, card: 2, choice: 0, target_seat: 1, target_species: 0, partner: None }).unwrap();
        assert_eq!(g.players[1].species[0].need(), 3);
        g.current = 0;
        // 溝通需夥伴
        g.apply_raw(Command::AddTrait { seat: 0, card: 2, choice: 0, target_seat: 0, target_species: 0, partner: Some(1) }).unwrap();
        assert_eq!(g.players[0].links.len(), 1);
    }

    #[test]
    fn attack_defenses_and_kill_scavenger() {
        let mut g = game(9);
        g.phase = Phase::Feeding;
        g.current = 0;
        g.pool = 5;
        let mut carnivore = Species::default();
        carnivore.traits = vec![T_CARNIVORE];
        let mut camouflaged = Species::default();
        camouflaged.traits = vec![T_CAMOUFLAGE];
        let mut scavenger = Species::default();
        scavenger.traits = vec![T_SCAVENGER];
        g.players[0].species = vec![carnivore];
        g.players[1].species = vec![camouflaged, Species::default()];
        g.players[2].species = vec![scavenger];
        // 偽裝無銳目不能攻
        assert!(!g.can_attack(0, 0, 1, 0));
        assert_eq!(
            g.apply_raw(Command::Attack { seat: 0, species: 0, target_seat: 1, target_species: 0 }),
            Err(MoveError::CannotAttack)
        );
        // 攻無防禦者：滅絕、攻擊者 +2 藍（食量2吃飽）、腐食 +1
        g.apply_raw(Command::Attack { seat: 0, species: 0, target_seat: 1, target_species: 1 }).unwrap();
        assert_eq!(g.players[1].species.len(), 1);
        assert_eq!(g.players[0].species[0].food, 2);
        assert!(g.players[0].species[0].fed());
        assert_eq!(g.players[2].species[0].food, 1);
    }

    #[test]
    fn feeding_extinction_draw_and_scoring() {
        let mut g = game(11);
        g.phase = Phase::Feeding;
        g.current = 0;
        g.pool = 1;
        g.players[0].species = vec![Species::default()];
        g.players[1].species = vec![Species::default()];
        g.players[2].species = vec![];
        for p in &mut g.players {
            p.hand.clear();
        }
        g.apply_raw(Command::Feed { seat: 0, species: 0 }).unwrap();
        assert_eq!(g.pool, 0);
        // 全員跳過 → 滅絕與抽牌
        for _ in 0..3 {
            let seat = g.current;
            g.apply_raw(Command::Pass { seat }).unwrap();
        }
        assert_eq!(g.phase, Phase::Evolution);
        assert_eq!(g.players[0].species.len(), 1); // 吃飽存活
        assert_eq!(g.players[1].species.len(), 0); // 未吃飽滅絕
        assert_eq!(g.players[0].hand.len(), 3); // 存活1+2
        assert_eq!(g.players[2].hand.len(), 6); // 無生物無手牌補6
        // 計分：生物2 + 性狀(1+加成)
        let mut sp = Species::default();
        sp.traits = vec![T_CARNIVORE, T_PARASITE];
        g.players[0].species = vec![sp];
        g.players[0].links.clear();
        assert_eq!(g.score_of(0), 2 + (1 + 1) + (1 + 2));
    }

    #[test]
    fn full_bot_game_finishes_and_record_validates() {
        let mut g = game(2026);
        g.play_out_with_bots();
        assert_eq!(g.phase, Phase::Finished);
        assert!(g.winner.is_some());
        let record = g.finish_record(Some(1_767_003_600_000)).unwrap();
        assert_eq!(record.game_id, "evolution");
        record.validate().unwrap();
        let back = GameRecord::from_json(&record.to_json()).unwrap();
        assert_eq!(back, record);
        let snap = g.save_snapshot("ev-autosave", Some(1_767_003_600_000)).unwrap();
        snap.validate().unwrap();
    }

    #[test]
    fn projection_hides_bot_hands() {
        let g = game(21);
        assert!(g.projection_json().contains("\"hand\":null"));
    }
}
