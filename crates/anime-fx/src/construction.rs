//! Construção completa (pedido do Jhonatan, 22h31) + interiores
//! (22h33): casa levantada de verdade, etapa a etapa — fundação,
//! tijolo a tijolo com argamassa (fileiras alternadas, vãos de porta
//! e janela), vigas/caibros, telhas fileira a fileira, porta,
//! vidros e pintura varrendo a fachada. Canteiro vivo: betoneira
//! girando, carrinho de mão, pilha de tijolos que diminui conforme
//! a parede sobe, sacos de cimento, tábuas e andaime. A casa pronta
//! é habitável e DESTRUTÍVEL (princípio: tudo físico): explosão e
//! golpe quebram tijolos/telhas, que caem como peças físicas com
//! gravidade, rotação, quique e empilhamento no chão. Entrar na
//! casa abre a porta e a fachada some em corte transversal (fade),
//! revelando o interior mobiliado e aceso: sala com sofá/TV/abajur
//! e cozinha com geladeira/fogão/mesa. Determinístico: mesma
//! sequência de passos = mesma obra; seek para trás reconstrói.

use anime_core::{Color, Vec2};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

/// Etapa atual da obra, derivada do progresso 0..=1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildStage {
    Idle,
    Foundation,
    Walls,
    Beams,
    Roof,
    Finish,
    Done,
}

/// Fase do ciclo do pedreiro (ordem 06h32): nada de poder —
/// o personagem busca, carrega, passa argamassa, assenta, bate
/// de leve e confere o nível, tijolo por tijolo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MasonPhase {
    #[default]
    ToPile,
    PickBrick,
    ToMortar,
    ScoopMortar,
    ToWall,
    SpreadMortar,
    PlaceBrick,
    TapBrick,
    CheckLevel,
    /// Sobe a escada do andaime com tijolo e colher na mão.
    ClimbScaffold,
    /// Desce do andaime para buscar mais material.
    DescendScaffold,
    /// Cansaço bateu: anda até o barril de água.
    ToWater,
    /// Pausa para beber água e recuperar o fôlego.
    DrinkWater,
    Done,
}

/// O que o pedreiro deve fazer neste quadro (o render traduz
/// para ação/velocidade do rig).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MasonAction {
    Walk,
    Carry,
    Crouch,
    Build,
    Idle,
    Climb,
    Drink,
    PushCart,
}

#[derive(Debug, Clone, Copy)]
pub struct MasonCommand {
    pub target_x: f32,
    pub action: MasonAction,
    pub facing: f32,
    pub carrying_brick: bool,
    pub mortar_loaded: bool,
    /// Topo do andaime sob os pés (INFINITY = chão).
    pub support_y: f32,
    /// Cansaço 0..=1 (suor, ritmo e pausa para água).
    pub fatigue: f32,
    pub pushing_cart: bool,
}

/// Um tijolo da parede: posição final, integridade própria e o
/// progresso da obra em que ele é assentado.
#[derive(Debug, Clone)]
pub struct Brick {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub integrity: f32,
    pub placed_at: f32,
    pub seed: u32,
    pub removed: bool,
}

/// Uma telha do telhado (fileiras de baixo para cima).
#[derive(Debug, Clone)]
pub struct RoofTile {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub integrity: f32,
    pub placed_at: f32,
    pub seed: u32,
    pub removed: bool,
}

/// Pedaço quebrado caindo: tijolo/telha com física própria.
#[derive(Debug, Clone)]
pub struct FallingPiece {
    pub pos: Vec2,
    pub vel: Vec2,
    pub angle: f32,
    pub ang_vel: f32,
    pub w: f32,
    pub h: f32,
    pub color: Color,
    pub settled: bool,
}

/// Resultado de danificar a casa (explosão/golpe).
#[derive(Debug, Clone, Default)]
pub struct HouseDamageReport {
    pub bricks_broken: usize,
    pub tiles_broken: usize,
    pub damage: f32,
}

impl HouseDamageReport {
    pub fn any(&self) -> bool {
        self.damage > 0.001
    }
}

fn hash(seed: u32) -> f32 {
    let mut x = seed.wrapping_mul(2654435761);
    x ^= x >> 15;
    x = x.wrapping_mul(2246822519);
    x ^= x >> 13;
    (x % 10000) as f32 / 10000.0
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color::rgba(
        lerp(a.r as f32, b.r as f32, t) as u8,
        lerp(a.g as f32, b.g as f32, t) as u8,
        lerp(a.b as f32, b.b as f32, t) as u8,
        lerp(a.a as f32, b.a as f32, t) as u8,
    )
}

/// Canteiro + casa. Inativo até `start_build`; depois a obra avança
/// sozinha no `step` até ficar pronta, habitável e destrutível.
#[derive(Debug, Clone)]
pub struct HouseSite {
    pub active: bool,
    pub center_x: f32,
    pub ground_y: f32,
    pub scale: f32,
    /// Progresso da obra 0..=1.
    pub progress: f32,
    /// Duração total da obra em segundos de cena.
    pub build_seconds: f32,
    pub building: bool,
    /// 0 = fachada fechada, 1 = corte transversal (interior visível).
    pub reveal: f32,
    pub reveal_target: f32,
    /// Abertura da porta 0..=1.
    pub door_open: f32,
    pub door_target: f32,
    /// Ângulo do tambor da betoneira (gira enquanto constrói).
    pub mixer_angle: f32,
    pub bricks: Vec<Brick>,
    pub tiles: Vec<RoofTile>,
    pub pieces: Vec<FallingPiece>,
    /// Obra manual do pedreiro: progresso NÃO avança sozinho;
    /// cada tijolo só entra na parede no fim do ciclo dele.
    pub manual_mason: bool,
    pub mason_phase: MasonPhase,
    pub mason_phase_t: f32,
    /// Segundos nominais por tijolo (ritmo acelerável).
    pub mason_cycle_seconds: f32,
    pub bricks_laid_by_hand: usize,
    pub carrying_brick: bool,
    pub mortar_loaded: bool,
    /// Cansaço acumulado assentando tijolos (0..=1).
    pub fatigue: f32,
    pub mason_actor_x: f32,
    pending_completed: bool,
}

impl HouseSite {
    pub fn new(width: f32, ground_y: f32, scale: f32) -> Self {
        Self {
            active: false,
            center_x: width * 0.5,
            ground_y,
            scale: if scale > 0.0 { scale } else { 1.0 },
            progress: 0.0,
            build_seconds: 14.0,
            building: false,
            reveal: 0.0,
            reveal_target: 0.0,
            door_open: 0.0,
            door_target: 0.0,
            mixer_angle: 0.0,
            bricks: Vec::new(),
            tiles: Vec::new(),
            pieces: Vec::new(),
            manual_mason: false,
            mason_phase: MasonPhase::ToPile,
            mason_phase_t: 0.0,
            mason_cycle_seconds: 4.5,
            bricks_laid_by_hand: 0,
            carrying_brick: false,
            mortar_loaded: false,
            fatigue: 0.0,
            mason_actor_x: 0.0,
            pending_completed: false,
        }
    }

    // Geometria da casa (coordenadas do mundo, já escaladas).
    pub fn wall_left(&self) -> f32 {
        self.center_x - 232.0 * self.scale
    }
    pub fn wall_right(&self) -> f32 {
        self.center_x + 232.0 * self.scale
    }
    pub fn wall_bottom(&self) -> f32 {
        self.ground_y - 14.0 * self.scale
    }
    pub fn wall_top(&self) -> f32 {
        self.wall_bottom() - 248.0 * self.scale
    }
    pub fn roof_apex_y(&self) -> f32 {
        self.wall_top() - 118.0 * self.scale
    }
    fn door_rect(&self) -> (f32, f32, f32, f32) {
        let s = self.scale;
        (
            self.center_x - 34.0 * s,
            self.wall_bottom() - 142.0 * s,
            68.0 * s,
            142.0 * s,
        )
    }
    fn window_rects(&self) -> [(f32, f32, f32, f32); 2] {
        let s = self.scale;
        let y = self.wall_bottom() - 208.0 * s;
        [
            (self.center_x - 176.0 * s, y, 78.0 * s, 76.0 * s),
            (self.center_x + 98.0 * s, y, 78.0 * s, 76.0 * s),
        ]
    }

    /// Começa a obra do zero no ponto dado, levando `seconds` de
    /// cena do terreno vazio à casa pintada e habitável.
    pub fn start_build(&mut self, center_x: f32, seconds: f32) {
        self.active = true;
        self.center_x = center_x;
        self.build_seconds = seconds.clamp(1.0, 120.0);
        self.progress = 0.0;
        self.building = true;
        self.reveal = 0.0;
        self.reveal_target = 0.0;
        self.door_open = 0.0;
        self.door_target = 0.0;
        self.mixer_angle = 0.0;
        self.pieces.clear();
        self.manual_mason = false;
        self.pending_completed = false;
        self.layout_bricks_and_tiles();
    }

    fn layout_bricks_and_tiles(&mut self) {
        let s = self.scale;
        let (dx, dy, dw, dh) = self.door_rect();
        let windows = self.window_rects();
        let overlaps = |x: f32, y: f32, w: f32, h: f32| -> bool {
            let hit = |rx: f32, ry: f32, rw: f32, rh: f32| {
                x < rx + rw - 2.0 && x + w > rx + 2.0 && y < ry + rh - 2.0 && y + h > ry + 2.0
            };
            hit(dx, dy, dw, dh) || windows.iter().any(|&(rx, ry, rw, rh)| hit(rx, ry, rw, rh))
        };
        // Parede tijolo a tijolo: fileiras de baixo para cima,
        // juntas desencontradas (meio tijolo) e sentido alternado,
        // como pedreiro andando pela parede.
        let brick_w = 36.0 * s;
        let brick_h = 15.0 * s;
        let gap = 3.0 * s;
        let rows = 14usize;
        let mut bricks: Vec<Brick> = Vec::new();
        for row in 0..rows {
            let y = self.wall_bottom() - (row as f32 + 1.0) * (brick_h + gap) + gap;
            let offset = if row % 2 == 1 { -brick_w * 0.5 } else { 0.0 };
            let mut row_bricks: Vec<Brick> = Vec::new();
            let mut x = self.wall_left() + offset;
            while x < self.wall_right() - 6.0 * s {
                let w = brick_w.min(self.wall_right() - x);
                if w > 12.0 * s && !overlaps(x, y, w, brick_h) {
                    row_bricks.push(Brick {
                        x,
                        y,
                        w,
                        h: brick_h,
                        integrity: 1.0,
                        placed_at: 0.0,
                        seed: (row * 131 + row_bricks.len() * 17 + 7) as u32,
                        removed: false,
                    });
                }
                x += brick_w + gap;
            }
            if row % 2 == 1 {
                row_bricks.reverse();
            }
            bricks.extend(row_bricks);
        }
        let total = bricks.len().max(1) as f32;
        for (i, b) in bricks.iter_mut().enumerate() {
            b.placed_at = 0.12 + 0.50 * (i as f32 / total);
        }
        self.bricks = bricks;

        // Telhas fileira a fileira, do beiral à cumeeira; a largura
        // da fileira encolhe conforme sobe o triângulo do telhado.
        let tile_w = 40.0 * s;
        let tile_h = 17.0 * s;
        let tile_rows = 7usize;
        let mut tiles: Vec<RoofTile> = Vec::new();
        for row in 0..tile_rows {
            let frac = row as f32 / tile_rows as f32;
            let y = self.wall_top() + 4.0 * s - (row as f32 + 1.0) * (tile_h + 1.0 * s);
            let half = lerp(262.0, 30.0, frac) * s;
            let mut x = self.center_x - half;
            let mut col = 0usize;
            while x < self.center_x + half - 8.0 * s {
                let w = tile_w.min(self.center_x + half - x);
                if w > 14.0 * s {
                    tiles.push(RoofTile {
                        x,
                        y,
                        w,
                        h: tile_h + 4.0 * s,
                        integrity: 1.0,
                        placed_at: 0.0,
                        seed: (row * 197 + col * 23 + 3) as u32,
                        removed: false,
                    });
                }
                x += tile_w + 2.0 * s;
                col += 1;
            }
        }
        let total = tiles.len().max(1) as f32;
        for (i, t) in tiles.iter_mut().enumerate() {
            t.placed_at = 0.72 + 0.16 * (i as f32 / total);
        }
        self.tiles = tiles;
    }

    pub fn pile_x(&self) -> f32 {
        self.wall_left() - 118.0 * self.scale
    }
    pub fn water_x(&self) -> f32 {
        (self.pile_x() - 150.0 * self.scale).max(70.0 * self.scale)
    }
    /// Altura do tablado do andaime para a fileira atual: parede
    /// baixa trabalha do chão; passou de ~6 fileiras, sobe.
    pub fn scaffold_height(&self) -> f32 {
        match self.next_brick() {
            Some(b) => {
                let rise = (self.ground_y - b.y - 128.0 * self.scale).max(0.0);
                (rise / (54.0 * self.scale)).ceil() * 54.0 * self.scale
            }
            None => 0.0,
        }
    }
    pub fn scaffold_deck_y(&self) -> f32 {
        self.ground_y - self.scaffold_height()
    }
    pub fn mortar_x(&self) -> f32 {
        self.wall_left() - 52.0 * self.scale
    }
    pub fn next_brick(&self) -> Option<&Brick> {
        self.bricks.get(self.bricks_laid_by_hand)
    }
    fn wall_stand_x(&self) -> f32 {
        match self.next_brick() {
            Some(b) => {
                (b.x + b.w * 0.5 - 58.0 * self.scale).max(self.wall_left() - 30.0 * self.scale)
            }
            None => self.center_x,
        }
    }

    /// Começa a parede MANUAL: fundação pronta, nenhum tijolo na
    /// parede; quem levanta é o personagem, ciclo a ciclo.
    /// `cycle_seconds` = ritmo por tijolo (acelerável no roteiro).
    pub fn start_manual_wall(&mut self, center_x: f32, cycle_seconds: f32) {
        self.active = true;
        self.center_x = center_x;
        self.manual_mason = true;
        self.building = false;
        self.mason_cycle_seconds = cycle_seconds.clamp(0.8, 30.0);
        self.build_seconds = self.mason_cycle_seconds * 220.0;
        self.progress = 0.12;
        self.reveal = 0.0;
        self.reveal_target = 0.0;
        self.door_open = 0.0;
        self.door_target = 0.0;
        self.pieces.clear();
        self.pending_completed = false;
        self.mason_phase = MasonPhase::ToPile;
        self.mason_phase_t = 0.0;
        self.bricks_laid_by_hand = 0;
        self.carrying_brick = false;
        self.mortar_loaded = false;
        self.fatigue = 0.0;
        self.layout_bricks_and_tiles();
    }

    /// Parede manual já com fileiras assentadas em dias anteriores
    /// (roteiro `rows`): ele continua de onde a obra parou — é o
    /// que pede andaime para as fileiras altas.
    pub fn start_manual_wall_rows(
        &mut self,
        center_x: f32,
        cycle_seconds: f32,
        initial_rows: usize,
    ) {
        self.start_manual_wall(center_x, cycle_seconds);
        let rows = initial_rows.min(12);
        let cutoff = self.wall_bottom() - rows as f32 * 18.0 * self.scale;
        self.bricks_laid_by_hand = self.bricks.iter().filter(|b| b.y >= cutoff - 1.0).count();
        let total = self.bricks.len().max(1) as f32;
        self.progress = 0.12 + 0.50 * (self.bricks_laid_by_hand as f32 / total);
    }

    fn set_phase(&mut self, phase: MasonPhase) {
        self.mason_phase = phase;
        self.mason_phase_t = 0.0;
    }

    /// Avança o ciclo do pedreiro conforme a posição real do
    /// ator: andar até a pilha, pegar, carregar até a argamassa,
    /// colher, andar até a parede, passar, assentar (só aqui o
    /// tijolo entra), bater de leve e conferir o nível.
    pub fn mason_step(&mut self, dt: f32, actor_x: f32) -> MasonCommand {
        let s = self.scale;
        let pace = (self.mason_cycle_seconds / 4.5).clamp(0.30, 2.2);
        let arrived = |target: f32| (actor_x - target).abs() < 16.0 * s;
        self.mason_actor_x = actor_x;
        if self.manual_mason && dt > 0.0 {
            self.mason_phase_t += dt;
            if self.mason_phase != MasonPhase::DrinkWater {
                self.fatigue = (self.fatigue + dt * 0.006).min(1.0);
            }
            self.mixer_angle += dt * 2.2;
            match self.mason_phase {
                MasonPhase::ToPile if arrived(self.pile_x()) => {
                    self.set_phase(MasonPhase::PickBrick)
                }
                MasonPhase::PickBrick if self.mason_phase_t >= 0.55 * pace => {
                    self.carrying_brick = true;
                    self.set_phase(MasonPhase::ToMortar);
                }
                MasonPhase::ToMortar if arrived(self.mortar_x()) => {
                    self.set_phase(MasonPhase::ScoopMortar)
                }
                MasonPhase::ScoopMortar if self.mason_phase_t >= 0.50 * pace => {
                    self.mortar_loaded = true;
                    self.set_phase(MasonPhase::ToWall);
                }
                MasonPhase::ToWall if arrived(self.wall_stand_x()) => {
                    if self.scaffold_height() > 1.0 {
                        self.set_phase(MasonPhase::ClimbScaffold);
                    } else {
                        self.set_phase(MasonPhase::SpreadMortar);
                    }
                }
                MasonPhase::ClimbScaffold if self.mason_phase_t >= 0.95 * pace => {
                    self.set_phase(MasonPhase::SpreadMortar)
                }
                MasonPhase::SpreadMortar if self.mason_phase_t >= 0.45 * pace => {
                    self.set_phase(MasonPhase::PlaceBrick)
                }
                MasonPhase::PlaceBrick if self.mason_phase_t >= 0.55 * pace => {
                    // O tijolo só existe na parede a partir daqui,
                    // assentado pelas mãos dele naquele ponto.
                    if self.bricks_laid_by_hand < self.bricks.len() {
                        self.bricks_laid_by_hand += 1;
                        self.fatigue = (self.fatigue + 0.17).min(1.0);
                        let total = self.bricks.len().max(1) as f32;
                        self.progress = 0.12 + 0.50 * (self.bricks_laid_by_hand as f32 / total);
                    }
                    self.carrying_brick = false;
                    self.mortar_loaded = false;
                    self.set_phase(MasonPhase::TapBrick);
                }
                MasonPhase::TapBrick if self.mason_phase_t >= 0.40 * pace => {
                    self.set_phase(MasonPhase::CheckLevel)
                }
                MasonPhase::CheckLevel if self.mason_phase_t >= 0.45 * pace => {
                    if self.bricks_laid_by_hand >= self.bricks.len() {
                        self.set_phase(MasonPhase::Done);
                        self.pending_completed = true;
                    } else if self.scaffold_height() > 1.0 {
                        self.set_phase(MasonPhase::DescendScaffold);
                    } else if self.fatigue >= 0.68 {
                        self.set_phase(MasonPhase::ToWater);
                    } else {
                        self.set_phase(MasonPhase::ToPile);
                    }
                }
                MasonPhase::DescendScaffold if self.mason_phase_t >= 0.85 * pace => {
                    if self.fatigue >= 0.68 {
                        self.set_phase(MasonPhase::ToWater);
                    } else {
                        self.set_phase(MasonPhase::ToPile);
                    }
                }
                MasonPhase::ToWater if arrived(self.water_x()) => {
                    self.set_phase(MasonPhase::DrinkWater)
                }
                MasonPhase::DrinkWater if self.mason_phase_t >= 1.7 * pace => {
                    self.fatigue = 0.05;
                    self.set_phase(MasonPhase::ToPile);
                }
                _ => {}
            }
        }
        let (target_x, action, facing) = match self.mason_phase {
            MasonPhase::ToPile => (self.pile_x(), MasonAction::Walk, -1.0),
            MasonPhase::PickBrick => (self.pile_x(), MasonAction::Crouch, -1.0),
            MasonPhase::ToMortar => (self.mortar_x(), MasonAction::Carry, 1.0),
            MasonPhase::ScoopMortar => (self.mortar_x(), MasonAction::Build, 1.0),
            MasonPhase::ToWall => (self.wall_stand_x(), MasonAction::Carry, 1.0),
            MasonPhase::SpreadMortar | MasonPhase::PlaceBrick | MasonPhase::TapBrick => {
                (self.wall_stand_x(), MasonAction::Build, 1.0)
            }
            MasonPhase::CheckLevel => (self.wall_stand_x(), MasonAction::Idle, 1.0),
            MasonPhase::ClimbScaffold | MasonPhase::DescendScaffold => {
                (self.wall_stand_x(), MasonAction::Climb, 1.0)
            }
            MasonPhase::ToWater => (self.water_x(), MasonAction::Walk, -1.0),
            MasonPhase::DrinkWater => (self.water_x(), MasonAction::Drink, -1.0),
            MasonPhase::Done => (self.wall_stand_x(), MasonAction::Idle, 1.0),
        };
        // Carrinho de mão a cada 3 tijolos: ele empurra o
        // carrinho com material da pilha até a argamassa.
        let pushing_cart = self.bricks_laid_by_hand % 3 == 1
            && matches!(self.mason_phase, MasonPhase::ToPile | MasonPhase::ToMortar);
        let action = if pushing_cart && action == MasonAction::Walk {
            MasonAction::PushCart
        } else {
            action
        };
        let deck = self.scaffold_deck_y();
        let support_y = match self.mason_phase {
            MasonPhase::SpreadMortar
            | MasonPhase::PlaceBrick
            | MasonPhase::TapBrick
            | MasonPhase::CheckLevel
                if self.scaffold_height() > 1.0 =>
            {
                deck
            }
            MasonPhase::ClimbScaffold => {
                let t = (self.mason_phase_t / (0.95 * pace)).clamp(0.0, 1.0);
                self.ground_y + (deck - self.ground_y) * t
            }
            MasonPhase::DescendScaffold => {
                let t = (self.mason_phase_t / (0.85 * pace)).clamp(0.0, 1.0);
                deck + (self.ground_y - deck) * t
            }
            _ => f32::INFINITY,
        };
        MasonCommand {
            target_x,
            action,
            facing,
            carrying_brick: self.carrying_brick,
            mortar_loaded: self.mortar_loaded,
            support_y,
            fatigue: self.fatigue,
            pushing_cart,
        }
    }

    pub fn stage(&self) -> BuildStage {
        if !self.active {
            BuildStage::Idle
        } else if self.progress >= 1.0 {
            BuildStage::Done
        } else if self.progress < 0.12 {
            BuildStage::Foundation
        } else if self.progress < 0.62 {
            BuildStage::Walls
        } else if self.progress < 0.72 {
            BuildStage::Beams
        } else if self.progress < 0.88 {
            BuildStage::Roof
        } else {
            BuildStage::Finish
        }
    }

    pub fn foundation_frac(&self) -> f32 {
        (self.progress / 0.12).clamp(0.0, 1.0)
    }
    pub fn walls_frac(&self) -> f32 {
        ((self.progress - 0.12) / 0.50).clamp(0.0, 1.0)
    }
    pub fn beams_frac(&self) -> f32 {
        ((self.progress - 0.62) / 0.10).clamp(0.0, 1.0)
    }
    pub fn roof_frac(&self) -> f32 {
        ((self.progress - 0.72) / 0.16).clamp(0.0, 1.0)
    }
    pub fn finish_frac(&self) -> f32 {
        ((self.progress - 0.88) / 0.12).clamp(0.0, 1.0)
    }

    pub fn bricks_placed(&self) -> usize {
        if self.manual_mason {
            return self.bricks_laid_by_hand.min(self.bricks.len());
        }
        self.bricks
            .iter()
            .filter(|b| !b.removed && self.progress >= b.placed_at)
            .count()
    }
    pub fn bricks_total(&self) -> usize {
        self.bricks.len()
    }
    pub fn tiles_placed(&self) -> usize {
        self.tiles
            .iter()
            .filter(|t| !t.removed && self.progress >= t.placed_at)
            .count()
    }
    pub fn tiles_total(&self) -> usize {
        self.tiles.len()
    }
    /// Material ainda no canteiro (1 = pilha cheia, 0 = tudo na parede).
    pub fn materials_remaining(&self) -> f32 {
        if self.manual_mason {
            1.0 - (self.bricks_laid_by_hand as f32 / self.bricks.len().max(1) as f32)
        } else {
            1.0 - self.walls_frac()
        }
    }
    pub fn is_done(&self) -> bool {
        self.active && self.progress >= 1.0
    }
    /// Integridade média do que já foi assentado (1 = intacta).
    pub fn integrity(&self) -> f32 {
        let mut sum = 0.0f32;
        let mut n = 0usize;
        for b in &self.bricks {
            if self.progress >= b.placed_at {
                sum += if b.removed { 0.0 } else { b.integrity };
                n += 1;
            }
        }
        for t in &self.tiles {
            if self.progress >= t.placed_at {
                sum += if t.removed { 0.0 } else { t.integrity };
                n += 1;
            }
        }
        if n == 0 {
            1.0
        } else {
            (sum / n as f32).clamp(0.0, 1.0)
        }
    }

    /// Entrar: porta abre e fachada some em corte transversal.
    pub fn enter(&mut self) {
        if self.active {
            self.door_target = 1.0;
            self.reveal_target = 1.0;
        }
    }
    /// Sair: interior some e a fachada volta.
    pub fn exit(&mut self) {
        self.door_target = 0.0;
        self.reveal_target = 0.0;
    }

    /// Obra recém-concluída neste passo (consumido uma vez).
    pub fn take_completed(&mut self) -> bool {
        std::mem::take(&mut self.pending_completed)
    }

    pub fn step(&mut self, dt: f32) {
        if !self.active || dt <= 0.0 {
            return;
        }
        if self.building {
            let before = self.progress;
            self.progress = (self.progress + dt / self.build_seconds).min(1.0);
            // Betoneira gira enquanto há argamassa para fazer.
            self.mixer_angle += dt * 5.2;
            if before < 1.0 && self.progress >= 1.0 {
                self.building = false;
                self.pending_completed = true;
            }
        }
        // Porta e corte transversal com mola suave independente de fps.
        let k = 1.0 - (-dt * 2.6).exp();
        self.reveal += (self.reveal_target - self.reveal) * k;
        let kd = 1.0 - (-dt * 4.0).exp();
        self.door_open += (self.door_target - self.door_open) * kd;
        // Peças quebradas: gravidade, rotação, quique e repouso.
        let ground = self.ground_y;
        for p in &mut self.pieces {
            if p.settled {
                continue;
            }
            p.vel.y += 1650.0 * self.scale * dt;
            p.pos.x += p.vel.x * dt;
            p.pos.y += p.vel.y * dt;
            p.angle += p.ang_vel * dt;
            if p.pos.y >= ground - p.h * 0.5 {
                p.pos.y = ground - p.h * 0.5;
                if p.vel.y > 180.0 * self.scale {
                    p.vel.y = -p.vel.y * 0.32;
                    p.vel.x *= 0.55;
                    p.ang_vel *= 0.5;
                } else {
                    p.vel = Vec2::ZERO;
                    p.ang_vel = 0.0;
                    p.settled = true;
                }
            }
        }
    }

    /// Explosão/onda de choque: tijolos e telhas no raio perdem
    /// integridade; os que zeram saem voando como peças físicas.
    pub fn apply_blast(&mut self, center: Vec2, radius: f32, force: f32) -> HouseDamageReport {
        let mut report = HouseDamageReport::default();
        if !self.active || radius <= 0.0 || force <= 0.0 {
            return report;
        }
        let mut spawned: Vec<FallingPiece> = Vec::new();
        for b in &mut self.bricks {
            if b.removed || self.progress < b.placed_at {
                continue;
            }
            let c = Vec2::new(b.x + b.w * 0.5, b.y + b.h * 0.5);
            let d = (c.x - center.x).hypot(c.y - center.y);
            if d < radius {
                let falloff = 1.0 - d / radius;
                let dmg = force * 0.55 * falloff * falloff + force * 0.10 * falloff;
                b.integrity -= dmg;
                report.damage += dmg.min(1.0);
                if b.integrity <= 0.0 {
                    b.removed = true;
                    report.bricks_broken += 1;
                    let dir = if c.x >= center.x { 1.0 } else { -1.0 };
                    spawned.push(FallingPiece {
                        pos: c,
                        vel: Vec2::new(
                            dir * (90.0 + 260.0 * falloff * force.min(2.0)) * self.scale,
                            (-160.0 - 240.0 * falloff) * self.scale,
                        ),
                        angle: 0.0,
                        ang_vel: dir * (2.0 + hash(b.seed) * 5.0),
                        w: b.w,
                        h: b.h,
                        color: brick_color(b.seed),
                        settled: false,
                    });
                }
            }
        }
        for t in &mut self.tiles {
            if t.removed || self.progress < t.placed_at {
                continue;
            }
            let c = Vec2::new(t.x + t.w * 0.5, t.y + t.h * 0.5);
            let d = (c.x - center.x).hypot(c.y - center.y);
            if d < radius {
                let falloff = 1.0 - d / radius;
                let dmg = force * 0.7 * falloff * falloff + force * 0.12 * falloff;
                t.integrity -= dmg;
                report.damage += dmg.min(1.0);
                if t.integrity <= 0.0 {
                    t.removed = true;
                    report.tiles_broken += 1;
                    let dir = if c.x >= center.x { 1.0 } else { -1.0 };
                    spawned.push(FallingPiece {
                        pos: c,
                        vel: Vec2::new(
                            dir * (120.0 + 300.0 * falloff * force.min(2.0)) * self.scale,
                            (-120.0 - 200.0 * falloff) * self.scale,
                        ),
                        angle: 0.0,
                        ang_vel: dir * (3.0 + hash(t.seed) * 6.0),
                        w: t.w,
                        h: t.h,
                        color: tile_color(t.seed),
                        settled: false,
                    });
                }
            }
        }
        self.pieces.extend(spawned);
        if self.pieces.len() > 240 {
            let excess = self.pieces.len() - 240;
            self.pieces.drain(0..excess);
        }
        report
    }

    /// Golpe direto (soco/chute) na parede: racha os tijolos perto
    /// do impacto; chute forte arranca tijolo.
    pub fn apply_impact(&mut self, pos: Vec2, power: f32, dir: f32) -> HouseDamageReport {
        let report = self.apply_blast(pos, 95.0 * self.scale, power * 0.85);
        let _ = dir;
        report
    }
}

fn brick_color(seed: u32) -> Color {
    let v = hash(seed);
    Color::rgb(
        (168.0 + v * 42.0) as u8,
        (74.0 + v * 26.0) as u8,
        (52.0 + v * 18.0) as u8,
    )
}

fn tile_color(seed: u32) -> Color {
    let v = hash(seed.wrapping_add(999));
    Color::rgb(
        (146.0 + v * 48.0) as u8,
        (58.0 + v * 22.0) as u8,
        (44.0 + v * 16.0) as u8,
    )
}

// ---------- desenho ----------

fn paint(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c.r, c.g, c.b, c.a);
    p.anti_alias = true;
    p
}

fn rect(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, c: Color) {
    if w <= 0.0 || h <= 0.0 || c.a == 0 {
        return;
    }
    if let Some(r) = tiny_skia::Rect::from_xywh(x, y, w, h) {
        pixmap.fill_rect(r, &paint(c), Transform::identity(), None);
    }
}

fn poly(pixmap: &mut Pixmap, pts: &[(f32, f32)], c: Color) {
    if pts.len() < 3 || c.a == 0 {
        return;
    }
    let mut pb = PathBuilder::new();
    pb.move_to(pts[0].0, pts[0].1);
    for &(x, y) in &pts[1..] {
        pb.line_to(x, y);
    }
    pb.close();
    if let Some(path) = pb.finish() {
        pixmap.fill_path(
            &path,
            &paint(c),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

fn line(pixmap: &mut Pixmap, a: Vec2, b: Vec2, w: f32, c: Color) {
    if c.a == 0 {
        return;
    }
    let mut pb = PathBuilder::new();
    pb.move_to(a.x, a.y);
    pb.line_to(b.x, b.y);
    if let Some(path) = pb.finish() {
        let stroke = Stroke {
            width: w,
            line_cap: tiny_skia::LineCap::Round,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &paint(c), &stroke, Transform::identity(), None);
    }
}

fn circle(pixmap: &mut Pixmap, center: Vec2, r: f32, c: Color) {
    if r <= 0.0 || c.a == 0 {
        return;
    }
    if let Some(path) = PathBuilder::from_circle(center.x, center.y, r) {
        pixmap.fill_path(
            &path,
            &paint(c),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

fn alpha(c: Color, f: f32) -> Color {
    c.with_alpha((c.a as f32 * f.clamp(0.0, 1.0)) as u8)
}

/// Casa + canteiro atrás dos personagens (interior incluído: quem
/// entra é desenhado por cima do cômodo, como dentro dele).
pub fn draw_house(pixmap: &mut Pixmap, house: &HouseSite, offset: Vec2, time: f32) {
    if !house.active {
        return;
    }
    let s = house.scale;
    let ox = offset.x;
    let oy = offset.y;
    let gy = house.ground_y + oy;
    let cx = house.center_x + ox;
    let left = house.wall_left() + ox;
    let right = house.wall_right() + ox;
    let bottom = house.wall_bottom() + oy;
    let top = house.wall_top() + oy;
    let apex = house.roof_apex_y() + oy;
    let reveal = house.reveal.clamp(0.0, 1.0);
    let facade_alpha = 1.0 - reveal * 0.94;

    // Sombra da casa no chão.
    rect(
        pixmap,
        left - 18.0 * s,
        gy - 3.0 * s,
        (right - left) + 52.0 * s,
        9.0 * s,
        Color::rgba(10, 12, 24, 70),
    );

    // Fundação: vala, sapata de concreto subindo e contrapiso.
    let found = house.foundation_frac();
    if found > 0.0 {
        let fw = (right - left + 28.0 * s) * found.min(1.0);
        rect(
            pixmap,
            cx - fw * 0.5,
            gy - 14.0 * s,
            fw,
            14.0 * s,
            Color::rgb(112, 116, 128),
        );
        rect(
            pixmap,
            cx - fw * 0.5,
            gy - 14.0 * s,
            fw,
            4.0 * s,
            Color::rgb(148, 152, 166),
        );
        // Vergalhões esperando a parede.
        if house.walls_frac() < 0.25 {
            for i in 0..9 {
                let x = left + 16.0 * s + i as f32 * 55.0 * s;
                line(
                    pixmap,
                    Vec2::new(x, gy - 12.0 * s),
                    Vec2::new(x, gy - (30.0 + hash(i as u32 * 31) * 12.0) * s),
                    2.4 * s,
                    Color::rgb(70, 72, 86),
                );
            }
        }
    }

    // Interior mobiliado (aparece no corte transversal).
    if reveal > 0.02 {
        draw_interior(pixmap, house, offset, time, reveal);
    }

    // Parede tijolo a tijolo com argamassa; o tijolo recém-assentado
    // desce deslizando e assenta com um respiro. Pintura varre da
    // esquerda para a direita na etapa de acabamento.
    let paint_front = lerp(left - 10.0 * s, right + 10.0 * s, house.finish_frac());
    // Fundo de argamassa atrás dos tijolos assentados.
    // Na parede manual o fundo de argamassa só existe atrás das
    // fileiras que ele já assentou — nada de painel pronto.
    let wall_h = if house.manual_mason {
        match house.next_brick() {
            Some(b) => (bottom - (b.y + oy)).max(0.0),
            None => bottom - top,
        }
    } else {
        (bottom - top) * house.walls_frac().powf(0.9)
    };
    if wall_h > 2.0 {
        rect(
            pixmap,
            left,
            bottom - wall_h,
            right - left,
            wall_h,
            alpha(Color::rgb(196, 186, 170), facade_alpha),
        );
    }
    for (bi, b) in house.bricks.iter().enumerate() {
        if b.removed || house.progress < b.placed_at {
            continue;
        }
        if house.manual_mason && bi >= house.bricks_laid_by_hand {
            continue;
        }
        let age = (house.progress - b.placed_at) * house.build_seconds;
        let settle = (age / 0.28).clamp(0.0, 1.0);
        let drop = (1.0 - settle) * (1.0 - settle) * 46.0 * s;
        let x = b.x + ox;
        let y = b.y + oy - drop;
        let mut c = brick_color(b.seed);
        if x + b.w * 0.5 < paint_front {
            // Pintado: creme quente, junta ainda visível de leve.
            c = lerp_color(c, Color::rgb(238, 220, 188), 0.82);
        }
        // Dano escurece e racha o tijolo.
        c = c.darken(0.55 + 0.45 * b.integrity.clamp(0.0, 1.0));
        rect(
            pixmap,
            x,
            y,
            b.w,
            b.h,
            alpha(c, facade_alpha * settle.max(0.25)),
        );
        rect(
            pixmap,
            x,
            y,
            b.w,
            2.2 * s,
            alpha(c.lighten(0.22), facade_alpha * settle.max(0.25)),
        );
        // Realismo do material: poros, grão e sombra de contato
        // da junta (luz direcional de cima-esquerda).
        for pore in 0..5 {
            let px = x + hash(b.seed * 7 + pore * 13) * (b.w - 4.0 * s);
            let py = y + 3.0 * s + hash(b.seed * 11 + pore * 17) * (b.h - 6.0 * s);
            rect(
                pixmap,
                px,
                py,
                2.2 * s,
                1.6 * s,
                alpha(c.darken(0.72), facade_alpha * 0.55),
            );
        }
        rect(
            pixmap,
            x,
            y + b.h - 2.4 * s,
            b.w,
            2.4 * s,
            alpha(Color::rgba(30, 18, 14, 90), facade_alpha),
        );
        rect(
            pixmap,
            x + b.w - 2.4 * s,
            y,
            2.4 * s,
            b.h,
            alpha(Color::rgba(30, 18, 14, 70), facade_alpha),
        );
        if b.integrity < 0.65 {
            line(
                pixmap,
                Vec2::new(x + b.w * 0.3, y + 1.0),
                Vec2::new(x + b.w * 0.55, y + b.h - 1.0),
                1.4 * s,
                alpha(Color::rgb(40, 26, 22), facade_alpha),
            );
        }
    }

    // Vãos: batentes de porta/janela surgem com a parede; vidro e
    // porta só no acabamento.
    let (dx, dy, dw, dh) = house.door_rect();
    let (dx, dy) = (dx + ox, dy + oy);
    if house.walls_frac() > 0.55 {
        rect(
            pixmap,
            dx - 5.0 * s,
            dy - 5.0 * s,
            dw + 10.0 * s,
            6.0 * s,
            alpha(Color::rgb(96, 64, 40), facade_alpha),
        );
        rect(
            pixmap,
            dx - 5.0 * s,
            dy,
            5.0 * s,
            dh,
            alpha(Color::rgb(96, 64, 40), facade_alpha),
        );
        rect(
            pixmap,
            dx + dw,
            dy,
            5.0 * s,
            dh,
            alpha(Color::rgb(96, 64, 40), facade_alpha),
        );
    }
    let finish = house.finish_frac();
    for &(wx, wy, ww, wh) in &house.window_rects() {
        let (wx, wy) = (wx + ox, wy + oy);
        if house.walls_frac() > 0.7 {
            let frame = alpha(Color::rgb(240, 236, 226), facade_alpha);
            rect(
                pixmap,
                wx - 4.0 * s,
                wy - 4.0 * s,
                ww + 8.0 * s,
                5.0 * s,
                frame,
            );
            rect(
                pixmap,
                wx - 4.0 * s,
                wy + wh - 1.0 * s,
                ww + 8.0 * s,
                5.0 * s,
                frame,
            );
            rect(pixmap, wx - 4.0 * s, wy, 5.0 * s, wh, frame);
            rect(pixmap, wx + ww - 1.0 * s, wy, 5.0 * s, wh, frame);
            // Vão escuro esperando o vidro.
            if finish <= 0.15 {
                rect(
                    pixmap,
                    wx,
                    wy,
                    ww,
                    wh,
                    alpha(Color::rgb(52, 48, 58), facade_alpha * 0.85),
                );
            }
        }
        if finish > 0.15 {
            let glass = lerp_color(Color::rgb(70, 96, 130), Color::rgb(168, 214, 240), finish);
            rect(pixmap, wx, wy, ww, wh, alpha(glass, facade_alpha * finish));
            // Reflexo diagonal + cruzeta.
            poly(
                pixmap,
                &[
                    (wx + ww * 0.12, wy + wh),
                    (wx + ww * 0.42, wy),
                    (wx + ww * 0.62, wy),
                    (wx + ww * 0.32, wy + wh),
                ],
                alpha(Color::rgba(255, 255, 255, 70), facade_alpha * finish),
            );
            line(
                pixmap,
                Vec2::new(wx + ww * 0.5, wy),
                Vec2::new(wx + ww * 0.5, wy + wh),
                3.0 * s,
                alpha(Color::rgb(240, 236, 226), facade_alpha),
            );
            line(
                pixmap,
                Vec2::new(wx, wy + wh * 0.5),
                Vec2::new(wx + ww, wy + wh * 0.5),
                3.0 * s,
                alpha(Color::rgb(240, 236, 226), facade_alpha),
            );
            // Floreira na janela pronta.
            if finish > 0.8 {
                rect(
                    pixmap,
                    wx - 2.0 * s,
                    wy + wh + 2.0 * s,
                    ww + 4.0 * s,
                    9.0 * s,
                    alpha(Color::rgb(120, 72, 44), facade_alpha),
                );
                for i in 0..6 {
                    let fx = wx + 8.0 * s + i as f32 * (ww - 14.0 * s) / 5.0;
                    circle(
                        pixmap,
                        Vec2::new(fx, wy + wh + 1.0 * s),
                        4.5 * s,
                        alpha(Color::rgb(74, 150, 74), facade_alpha),
                    );
                    circle(
                        pixmap,
                        Vec2::new(fx, wy + wh - 3.0 * s),
                        3.2 * s,
                        alpha(Color::rgb(240, 110, 150), facade_alpha),
                    );
                }
            }
        }
    }
    // Porta de madeira que abre girando (largura aparente encolhe).
    if finish > 0.3 {
        let door_w = dw * (1.0 - house.door_open * 0.86);
        let door_c = Color::rgb(122, 76, 42);
        rect(
            pixmap,
            dx,
            dy + (1.0 - finish) * 8.0 * s,
            door_w,
            dh,
            alpha(door_c, facade_alpha.max(reveal * 0.9)),
        );
        rect(
            pixmap,
            dx + 7.0 * s,
            dy + 12.0 * s,
            (door_w - 14.0 * s).max(0.0),
            dh * 0.34,
            alpha(door_c.darken(0.82), facade_alpha.max(reveal * 0.9)),
        );
        rect(
            pixmap,
            dx + 7.0 * s,
            dy + dh * 0.56,
            (door_w - 14.0 * s).max(0.0),
            dh * 0.34,
            alpha(door_c.darken(0.82), facade_alpha.max(reveal * 0.9)),
        );
        if door_w > 16.0 * s {
            circle(
                pixmap,
                Vec2::new(dx + door_w - 9.0 * s, dy + dh * 0.52),
                3.6 * s,
                alpha(Color::rgb(232, 196, 96), facade_alpha.max(reveal * 0.9)),
            );
        }
        // Degrau e caminho de pedras.
        rect(
            pixmap,
            dx - 8.0 * s,
            gy - 6.0 * s,
            dw + 16.0 * s,
            6.0 * s,
            Color::rgb(140, 140, 150),
        );
        for i in 0..3 {
            let pw = (52.0 - i as f32 * 8.0) * s;
            rect(
                pixmap,
                cx - pw * 0.5,
                gy + (4.0 + i as f32 * 9.0) * s,
                pw,
                6.0 * s,
                Color::rgba(150, 150, 160, 200),
            );
        }
    }

    // Estrutura do telhado: viga, caibros e empena aparecendo.
    let beams = house.beams_frac();
    if beams > 0.0 {
        // Empena (triângulo) sobe com a estrutura.
        let gable_h = (top - apex) * beams;
        poly(
            pixmap,
            &[
                (left + 6.0 * s, top),
                (right - 6.0 * s, top),
                (cx, top - gable_h),
            ],
            alpha(Color::rgb(226, 204, 172), facade_alpha),
        );
        // Estrutura: duas águas (beiral -> cumeeira), pontalete
        // central e tirante horizontal, aparecendo por partes.
        let wood = alpha(Color::rgb(110, 76, 46), facade_alpha);
        let slope = |from: Vec2, to: Vec2, frac: f32| {
            Vec2::new(lerp(from.x, to.x, frac), lerp(from.y, to.y, frac))
        };
        let left_eave = Vec2::new(left - 24.0 * s, top + 6.0 * s);
        let right_eave = Vec2::new(right + 24.0 * s, top + 6.0 * s);
        let peak = Vec2::new(cx, apex);
        line(
            pixmap,
            left_eave,
            slope(left_eave, peak, beams),
            7.0 * s,
            wood,
        );
        line(
            pixmap,
            right_eave,
            slope(right_eave, peak, beams),
            7.0 * s,
            wood,
        );
        if beams > 0.45 {
            line(
                pixmap,
                Vec2::new(cx, top),
                Vec2::new(cx, apex + 6.0 * s),
                6.0 * s,
                wood,
            );
        }
        if beams > 0.7 {
            let cy = lerp(top, apex, 0.52);
            let half = lerp(right - cx, 0.0, 0.52);
            line(
                pixmap,
                Vec2::new(cx - half, cy),
                Vec2::new(cx + half, cy),
                5.0 * s,
                wood,
            );
        }
        rect(
            pixmap,
            left - 26.0 * s,
            top + 2.0 * s,
            (right - left) + 52.0 * s,
            7.0 * s,
            alpha(Color::rgb(96, 64, 40), facade_alpha),
        );
    }

    // Telhas fileira a fileira, com sombra de sobreposição.
    for t in &house.tiles {
        if t.removed || house.progress < t.placed_at {
            continue;
        }
        let age = (house.progress - t.placed_at) * house.build_seconds;
        let settle = (age / 0.24).clamp(0.0, 1.0);
        let drop = (1.0 - settle) * (1.0 - settle) * 38.0 * s;
        let x = t.x + ox;
        let y = t.y + oy - drop;
        let mut c = tile_color(t.seed);
        c = c.darken(0.55 + 0.45 * t.integrity.clamp(0.0, 1.0));
        rect(pixmap, x, y, t.w, t.h, alpha(c, settle.max(0.3)));
        rect(
            pixmap,
            x,
            y + t.h - 4.0 * s,
            t.w,
            4.0 * s,
            alpha(c.darken(0.68), settle.max(0.3)),
        );
        line(
            pixmap,
            Vec2::new(x + t.w * 0.5, y + 2.0 * s),
            Vec2::new(x + t.w * 0.5, y + t.h - 3.0 * s),
            2.0 * s,
            alpha(c.darken(0.78), settle.max(0.3)),
        );
    }
    // Arremate das águas: linha diagonal do beiral à cumeeira por
    // cima das telhas, definindo a inclinação do telhado.
    if house.roof_frac() > 0.05 {
        let trim = Color::rgb(104, 44, 34);
        let frac = house.roof_frac();
        let le = Vec2::new(left - 26.0 * s, top + 8.0 * s);
        let re = Vec2::new(right + 26.0 * s, top + 8.0 * s);
        let peak = Vec2::new(cx, apex - 2.0 * s);
        line(
            pixmap,
            le,
            Vec2::new(lerp(le.x, peak.x, frac), lerp(le.y, peak.y, frac)),
            8.0 * s,
            trim,
        );
        line(
            pixmap,
            re,
            Vec2::new(lerp(re.x, peak.x, frac), lerp(re.y, peak.y, frac)),
            8.0 * s,
            trim,
        );
    }
    // Cumeeira quando o telhado fecha.
    if house.roof_frac() > 0.92 {
        rect(
            pixmap,
            cx - 44.0 * s,
            apex - 7.0 * s,
            88.0 * s,
            10.0 * s,
            Color::rgb(128, 54, 40),
        );
    }
    // Chaminé no acabamento, com fumacinha viva.
    if finish > 0.55 {
        let chx = cx + 128.0 * s;
        let chy = apex + 34.0 * s;
        rect(
            pixmap,
            chx,
            chy,
            34.0 * s,
            62.0 * s,
            alpha(Color::rgb(150, 84, 62), finish),
        );
        rect(
            pixmap,
            chx - 4.0 * s,
            chy - 7.0 * s,
            42.0 * s,
            9.0 * s,
            alpha(Color::rgb(110, 112, 124), finish),
        );
        for i in 0..4 {
            let p = ((time * 0.22 + i as f32 * 0.25) % 1.0).clamp(0.0, 1.0);
            circle(
                pixmap,
                Vec2::new(chx + 17.0 * s + p * 26.0 * s, chy - 14.0 * s - p * 52.0 * s),
                (6.0 + p * 13.0) * s,
                Color::rgba(225, 228, 238, (90.0 * (1.0 - p) * finish) as u8),
            );
        }
    }

    // Andaime enquanto a parede/telhado sobem; some no acabamento.
    let scaffold_a = if house.walls_frac() > 0.15 && finish < 0.4 {
        (1.0 - finish / 0.4).clamp(0.0, 1.0)
    } else {
        0.0
    };
    if scaffold_a > 0.02 {
        let sx = right + 26.0 * s;
        let pole = alpha(Color::rgb(120, 124, 138), scaffold_a);
        for i in 0..3 {
            let x = sx + i as f32 * 44.0 * s;
            line(
                pixmap,
                Vec2::new(x, gy),
                Vec2::new(x, top - 30.0 * s),
                4.0 * s,
                pole,
            );
        }
        for lvl in 0..3 {
            let y = gy - (70.0 + lvl as f32 * 78.0) * s;
            rect(
                pixmap,
                sx - 8.0 * s,
                y,
                104.0 * s,
                7.0 * s,
                alpha(Color::rgb(150, 108, 66), scaffold_a),
            );
            line(
                pixmap,
                Vec2::new(sx, y + 70.0 * s),
                Vec2::new(sx + 88.0 * s, y),
                2.6 * s,
                pole,
            );
        }
    }

    if house.manual_mason {
        draw_mason_site(pixmap, house, offset, time);
    } else {
        draw_site_tools(pixmap, house, offset, time);
    }

    // Peças quebradas caindo/empilhadas na frente da casa.
    for p in &house.pieces {
        let c = Vec2::new(p.pos.x + ox, p.pos.y + oy);
        let (cos, sin) = (p.angle.cos(), p.angle.sin());
        let hw = p.w * 0.5;
        let hh = p.h * 0.5;
        let corner = |dx: f32, dy: f32| (c.x + dx * cos - dy * sin, c.y + dx * sin + dy * cos);
        poly(
            pixmap,
            &[
                corner(-hw, -hh),
                corner(hw, -hh),
                corner(hw, hh),
                corner(-hw, hh),
            ],
            p.color,
        );
    }
}

/// Canteiro do pedreiro manual: pilha de tijolos de onde ele
/// pega um a um, caixa de argamassa, linha-guia esticada na
/// fileira atual e nível apoiado no último tijolo assentado.
fn draw_mason_site(pixmap: &mut Pixmap, house: &HouseSite, offset: Vec2, _time: f32) {
    let s = house.scale;
    let gy = house.ground_y + offset.y;
    // Pilha de tijolos (diminui conforme ele assenta).
    let pile_x = house.pile_x() + offset.x - 52.0 * s;
    let rows = ((house.materials_remaining() * 7.0).ceil() as usize).clamp(1, 7);
    rect(
        pixmap,
        pile_x - 6.0 * s,
        gy - 4.0 * s,
        118.0 * s,
        5.0 * s,
        Color::rgb(120, 96, 64),
    );
    for row in 0..rows {
        for col in 0..3 {
            let x = pile_x + col as f32 * 37.0 * s + (row % 2) as f32 * 9.0 * s;
            let y = gy - 6.0 * s - (row as f32 + 1.0) * 16.0 * s;
            let c = brick_color((row * 19 + col * 7 + 3) as u32);
            rect(pixmap, x, y, 35.0 * s, 14.0 * s, c);
            rect(pixmap, x, y, 35.0 * s, 2.4 * s, c.lighten(0.22));
            rect(
                pixmap,
                x,
                y + 11.6 * s,
                35.0 * s,
                2.4 * s,
                Color::rgba(30, 18, 14, 80),
            );
        }
    }
    // Caixa de argamassa com massa cinzenta e colher descansando.
    let mx = house.mortar_x() + offset.x - 34.0 * s;
    poly(
        pixmap,
        &[
            (mx, gy - 30.0 * s),
            (mx + 68.0 * s, gy - 30.0 * s),
            (mx + 58.0 * s, gy - 4.0 * s),
            (mx + 10.0 * s, gy - 4.0 * s),
        ],
        Color::rgb(86, 92, 104),
    );
    rect(
        pixmap,
        mx + 4.0 * s,
        gy - 36.0 * s,
        60.0 * s,
        9.0 * s,
        Color::rgb(178, 172, 160),
    );
    circle(
        pixmap,
        Vec2::new(mx + 22.0 * s, gy - 37.0 * s),
        7.0 * s,
        Color::rgb(190, 184, 170),
    );
    circle(
        pixmap,
        Vec2::new(mx + 44.0 * s, gy - 38.0 * s),
        6.0 * s,
        Color::rgb(168, 162, 150),
    );
    // Andaime tubular com tablado e escada (parede alta): postes,
    // travessas diagonais, pranchas e degraus até o tablado.
    let deck_h = house.scaffold_height();
    if deck_h > 1.0 {
        let deck_y = gy - deck_h;
        let x0 = house.wall_left() + offset.x - 46.0 * s;
        let x1 = house.wall_right() + offset.x + 10.0 * s;
        let tube = Color::rgb(96, 104, 116);
        for x in [x0, (x0 + x1) * 0.5, x1] {
            line(
                pixmap,
                Vec2::new(x, gy),
                Vec2::new(x, deck_y - 44.0 * s),
                5.0 * s,
                tube,
            );
        }
        line(
            pixmap,
            Vec2::new(x0, deck_y - 44.0 * s),
            Vec2::new(x1, deck_y - 44.0 * s),
            4.0 * s,
            tube,
        );
        line(
            pixmap,
            Vec2::new(x0, gy - 6.0 * s),
            Vec2::new((x0 + x1) * 0.5, deck_y),
            3.2 * s,
            tube.darken(0.82),
        );
        line(
            pixmap,
            Vec2::new((x0 + x1) * 0.5, gy - 6.0 * s),
            Vec2::new(x1, deck_y),
            3.2 * s,
            tube.darken(0.82),
        );
        // Tablado de pranchas com veio de madeira.
        rect(
            pixmap,
            x0 - 8.0 * s,
            deck_y - 7.0 * s,
            x1 - x0 + 16.0 * s,
            8.0 * s,
            Color::rgb(158, 116, 72),
        );
        for i in 0..9 {
            let x = x0 + i as f32 * (x1 - x0) / 8.0;
            line(
                pixmap,
                Vec2::new(x, deck_y - 7.0 * s),
                Vec2::new(x, deck_y + 1.0 * s),
                1.8 * s,
                Color::rgb(116, 82, 48),
            );
        }
        // Escada inclinada com degraus até o tablado.
        let lad_x = x0 - 64.0 * s;
        line(
            pixmap,
            Vec2::new(lad_x, gy),
            Vec2::new(x0 - 6.0 * s, deck_y),
            4.5 * s,
            Color::rgb(140, 102, 62),
        );
        line(
            pixmap,
            Vec2::new(lad_x + 20.0 * s, gy),
            Vec2::new(x0 + 14.0 * s, deck_y),
            4.5 * s,
            Color::rgb(140, 102, 62),
        );
        let steps = ((deck_h / (26.0 * s)) as usize).max(2);
        for i in 1..steps {
            let t = i as f32 / steps as f32;
            let y = gy + (deck_y - gy) * t;
            let xa = lad_x + (x0 - 6.0 * s - lad_x) * t;
            line(
                pixmap,
                Vec2::new(xa, y),
                Vec2::new(xa + 20.0 * s, y),
                3.4 * s,
                Color::rgb(168, 126, 78),
            );
        }
    }
    // Barril de água com caneca (pausa do pedreiro cansado).
    let wx = house.water_x() + offset.x - 24.0 * s;
    rect(
        pixmap,
        wx,
        gy - 52.0 * s,
        48.0 * s,
        52.0 * s,
        Color::rgb(52, 104, 168),
    );
    rect(
        pixmap,
        wx,
        gy - 52.0 * s,
        48.0 * s,
        7.0 * s,
        Color::rgb(120, 190, 240),
    );
    rect(
        pixmap,
        wx,
        gy - 34.0 * s,
        48.0 * s,
        5.0 * s,
        Color::rgb(36, 72, 120),
    );
    rect(
        pixmap,
        wx + 52.0 * s,
        gy - 30.0 * s,
        13.0 * s,
        16.0 * s,
        Color::rgb(226, 232, 240),
    );
    // Carrinho de mão: empurrado por ele a cada 3 tijolos,
    // senão estacionado junto à pilha com tijolos dentro.
    let pushing = house.bricks_laid_by_hand % 3 == 1
        && matches!(house.mason_phase, MasonPhase::ToPile | MasonPhase::ToMortar);
    let cart_x = if pushing {
        house.mason_actor_x + offset.x - 58.0 * s
    } else {
        house.pile_x() + offset.x - 118.0 * s
    };
    let wheel_y = gy - 11.0 * s;
    circle(
        pixmap,
        Vec2::new(cart_x + 14.0 * s, wheel_y),
        11.0 * s,
        Color::rgb(34, 36, 42),
    );
    circle(
        pixmap,
        Vec2::new(cart_x + 14.0 * s, wheel_y),
        4.5 * s,
        Color::rgb(150, 156, 168),
    );
    poly(
        pixmap,
        &[
            (cart_x, gy - 42.0 * s),
            (cart_x + 66.0 * s, gy - 42.0 * s),
            (cart_x + 52.0 * s, gy - 18.0 * s),
            (cart_x + 12.0 * s, gy - 18.0 * s),
        ],
        Color::rgb(64, 132, 84),
    );
    rect(
        pixmap,
        cart_x + 6.0 * s,
        gy - 54.0 * s,
        30.0 * s,
        13.0 * s,
        brick_color(9),
    );
    rect(
        pixmap,
        cart_x + 28.0 * s,
        gy - 54.0 * s,
        30.0 * s,
        13.0 * s,
        brick_color(21),
    );
    line(
        pixmap,
        Vec2::new(cart_x + 58.0 * s, gy - 30.0 * s),
        Vec2::new(cart_x + 86.0 * s, gy - 40.0 * s),
        4.5 * s,
        Color::rgb(110, 96, 80),
    );
    line(
        pixmap,
        Vec2::new(cart_x + 50.0 * s, gy - 18.0 * s),
        Vec2::new(cart_x + 58.0 * s, gy - 2.0 * s),
        4.0 * s,
        Color::rgb(90, 96, 106),
    );
    // Linha-guia da fileira + nível no último tijolo assentado.
    if let Some(next) = house.next_brick() {
        let y = next.y + offset.y;
        line(
            pixmap,
            Vec2::new(house.wall_left() + offset.x - 14.0 * s, y),
            Vec2::new(house.wall_right() + offset.x + 14.0 * s, y),
            1.6 * s,
            Color::rgba(250, 240, 200, 190),
        );
    }
    if house.mason_phase == MasonPhase::CheckLevel && house.bricks_laid_by_hand > 0 {
        if let Some(last) = house.bricks.get(house.bricks_laid_by_hand - 1) {
            let x = last.x + offset.x - 8.0 * s;
            let y = last.y + offset.y - 9.0 * s;
            rect(pixmap, x, y, 58.0 * s, 8.0 * s, Color::rgb(240, 196, 60));
            rect(
                pixmap,
                x + 22.0 * s,
                y + 1.5 * s,
                14.0 * s,
                5.0 * s,
                Color::rgba(150, 230, 190, 230),
            );
            circle(
                pixmap,
                Vec2::new(x + 29.0 * s, y + 4.0 * s),
                2.2 * s,
                Color::rgba(255, 255, 255, 220),
            );
        }
    }
}

/// Interior mobiliado e aceso, revelado pelo corte transversal.
fn draw_interior(pixmap: &mut Pixmap, house: &HouseSite, offset: Vec2, time: f32, reveal: f32) {
    let s = house.scale;
    let ox = offset.x;
    let oy = offset.y;
    let left = house.wall_left() + ox + 8.0 * s;
    let right = house.wall_right() + ox - 8.0 * s;
    let bottom = house.wall_bottom() + oy;
    let top = house.wall_top() + oy + 8.0 * s;
    let cx = house.center_x + ox;
    let a = reveal;
    // Parede interna quente + piso de madeira com tábuas.
    rect(
        pixmap,
        left,
        top,
        right - left,
        bottom - top,
        alpha(Color::rgb(244, 228, 200), a),
    );
    rect(
        pixmap,
        left,
        bottom - 26.0 * s,
        right - left,
        26.0 * s,
        alpha(Color::rgb(150, 102, 62), a),
    );
    for i in 0..10 {
        let x = left + i as f32 * (right - left) / 10.0;
        line(
            pixmap,
            Vec2::new(x, bottom - 26.0 * s),
            Vec2::new(x - 8.0 * s, bottom),
            1.6 * s,
            alpha(Color::rgb(116, 76, 44), a),
        );
    }
    // Divisória sala/cozinha com vão de passagem.
    let div_x = cx + 58.0 * s;
    rect(
        pixmap,
        div_x,
        top,
        8.0 * s,
        (bottom - 26.0 * s) - top - 118.0 * s,
        alpha(Color::rgb(232, 210, 180), a),
    );
    // Tapete da sala.
    rect(
        pixmap,
        left + 34.0 * s,
        bottom - 24.0 * s,
        168.0 * s,
        15.0 * s,
        alpha(Color::rgb(178, 62, 70), a),
    );
    rect(
        pixmap,
        left + 44.0 * s,
        bottom - 21.0 * s,
        148.0 * s,
        9.0 * s,
        alpha(Color::rgb(214, 140, 96), a),
    );
    // Sofá.
    let sofa_x = left + 26.0 * s;
    let sofa_y = bottom - 78.0 * s;
    rect(
        pixmap,
        sofa_x,
        sofa_y,
        118.0 * s,
        42.0 * s,
        alpha(Color::rgb(62, 110, 168), a),
    );
    rect(
        pixmap,
        sofa_x - 10.0 * s,
        sofa_y + 14.0 * s,
        20.0 * s,
        44.0 * s,
        alpha(Color::rgb(50, 92, 144), a),
    );
    rect(
        pixmap,
        sofa_x + 108.0 * s,
        sofa_y + 14.0 * s,
        20.0 * s,
        44.0 * s,
        alpha(Color::rgb(50, 92, 144), a),
    );
    rect(
        pixmap,
        sofa_x + 8.0 * s,
        sofa_y + 34.0 * s,
        48.0 * s,
        22.0 * s,
        alpha(Color::rgb(82, 132, 190), a),
    );
    rect(
        pixmap,
        sofa_x + 60.0 * s,
        sofa_y + 34.0 * s,
        48.0 * s,
        22.0 * s,
        alpha(Color::rgb(82, 132, 190), a),
    );
    rect(
        pixmap,
        sofa_x + 16.0 * s,
        sofa_y + 10.0 * s,
        30.0 * s,
        26.0 * s,
        alpha(Color::rgb(240, 176, 72), a),
    );
    // TV ligada na parede, imagem animada.
    let tv_x = left + 158.0 * s;
    let tv_y = top + 44.0 * s;
    rect(
        pixmap,
        tv_x,
        tv_y,
        96.0 * s,
        58.0 * s,
        alpha(Color::rgb(24, 26, 36), a),
    );
    let flicker = 0.75 + 0.25 * (time * 7.0).sin();
    rect(
        pixmap,
        tv_x + 5.0 * s,
        tv_y + 5.0 * s,
        86.0 * s,
        48.0 * s,
        alpha(
            Color::rgb(
                (70.0 * flicker) as u8,
                (150.0 * flicker) as u8,
                (220.0 * flicker) as u8,
            ),
            a,
        ),
    );
    circle(
        pixmap,
        Vec2::new(tv_x + 66.0 * s, tv_y + 20.0 * s),
        9.0 * s,
        alpha(Color::rgb(255, 226, 130), a),
    );
    poly(
        pixmap,
        &[
            (tv_x + 5.0 * s, tv_y + 53.0 * s),
            (tv_x + 38.0 * s, tv_y + 26.0 * s),
            (tv_x + 62.0 * s, tv_y + 53.0 * s),
        ],
        alpha(Color::rgb(52, 140, 92), a),
    );
    // Quadro na parede + abajur aceso.
    rect(
        pixmap,
        left + 40.0 * s,
        top + 30.0 * s,
        58.0 * s,
        44.0 * s,
        alpha(Color::rgb(110, 76, 46), a),
    );
    rect(
        pixmap,
        left + 45.0 * s,
        top + 35.0 * s,
        48.0 * s,
        34.0 * s,
        alpha(Color::rgb(170, 214, 240), a),
    );
    circle(
        pixmap,
        Vec2::new(left + 80.0 * s, top + 46.0 * s),
        7.0 * s,
        alpha(Color::rgb(255, 214, 96), a),
    );
    let lamp_x = left + 150.0 * s;
    line(
        pixmap,
        Vec2::new(lamp_x, bottom - 26.0 * s),
        Vec2::new(lamp_x, bottom - 96.0 * s),
        4.0 * s,
        alpha(Color::rgb(70, 60, 52), a),
    );
    poly(
        pixmap,
        &[
            (lamp_x - 17.0 * s, bottom - 96.0 * s),
            (lamp_x + 17.0 * s, bottom - 96.0 * s),
            (lamp_x + 11.0 * s, bottom - 122.0 * s),
            (lamp_x - 11.0 * s, bottom - 122.0 * s),
        ],
        alpha(Color::rgb(255, 206, 110), a),
    );
    circle(
        pixmap,
        Vec2::new(lamp_x, bottom - 104.0 * s),
        34.0 * s,
        Color::rgba(255, 220, 150, (52.0 * a) as u8),
    );
    // Cozinha: geladeira, fogão com panela e mesa com cadeiras.
    let kx = div_x + 26.0 * s;
    rect(
        pixmap,
        kx,
        bottom - 138.0 * s,
        52.0 * s,
        112.0 * s,
        alpha(Color::rgb(214, 220, 228), a),
    );
    line(
        pixmap,
        Vec2::new(kx, bottom - 102.0 * s),
        Vec2::new(kx + 52.0 * s, bottom - 102.0 * s),
        2.4 * s,
        alpha(Color::rgb(150, 158, 170), a),
    );
    line(
        pixmap,
        Vec2::new(kx + 44.0 * s, bottom - 128.0 * s),
        Vec2::new(kx + 44.0 * s, bottom - 110.0 * s),
        3.4 * s,
        alpha(Color::rgb(120, 128, 142), a),
    );
    let stove_x = kx + 62.0 * s;
    rect(
        pixmap,
        stove_x,
        bottom - 88.0 * s,
        56.0 * s,
        62.0 * s,
        alpha(Color::rgb(238, 238, 242), a),
    );
    rect(
        pixmap,
        stove_x + 6.0 * s,
        bottom - 66.0 * s,
        44.0 * s,
        34.0 * s,
        alpha(Color::rgb(40, 42, 54), a),
    );
    circle(
        pixmap,
        Vec2::new(stove_x + 16.0 * s, bottom - 90.0 * s),
        8.0 * s,
        alpha(Color::rgb(36, 36, 44), a),
    );
    circle(
        pixmap,
        Vec2::new(stove_x + 40.0 * s, bottom - 90.0 * s),
        8.0 * s,
        alpha(Color::rgb(36, 36, 44), a),
    );
    // Panela com vapor subindo.
    rect(
        pixmap,
        stove_x + 26.0 * s,
        bottom - 106.0 * s,
        30.0 * s,
        16.0 * s,
        alpha(Color::rgb(150, 156, 170), a),
    );
    for i in 0..3 {
        let p = ((time * 0.5 + i as f32 * 0.33) % 1.0).clamp(0.0, 1.0);
        circle(
            pixmap,
            Vec2::new(
                stove_x + 41.0 * s + (p * 9.0).sin() * 5.0 * s,
                bottom - 112.0 * s - p * 34.0 * s,
            ),
            (4.0 + p * 6.0) * s,
            Color::rgba(240, 244, 250, (110.0 * (1.0 - p) * a) as u8),
        );
    }
    // Mesa posta.
    let table_x = right - 118.0 * s;
    rect(
        pixmap,
        table_x,
        bottom - 74.0 * s,
        104.0 * s,
        8.0 * s,
        alpha(Color::rgb(140, 94, 56), a),
    );
    for lx in [table_x + 8.0 * s, table_x + 88.0 * s] {
        rect(
            pixmap,
            lx,
            bottom - 66.0 * s,
            7.0 * s,
            40.0 * s,
            alpha(Color::rgb(116, 76, 44), a),
        );
    }
    circle(
        pixmap,
        Vec2::new(table_x + 30.0 * s, bottom - 78.0 * s),
        11.0 * s,
        alpha(Color::rgb(250, 250, 252), a),
    );
    circle(
        pixmap,
        Vec2::new(table_x + 72.0 * s, bottom - 78.0 * s),
        11.0 * s,
        alpha(Color::rgb(250, 250, 252), a),
    );
    circle(
        pixmap,
        Vec2::new(table_x + 52.0 * s, bottom - 84.0 * s),
        8.0 * s,
        alpha(Color::rgb(220, 84, 64), a),
    );
    // Lustre aceso no teto tingindo o cômodo.
    line(
        pixmap,
        Vec2::new(cx, top),
        Vec2::new(cx, top + 26.0 * s),
        3.0 * s,
        alpha(Color::rgb(80, 70, 60), a),
    );
    circle(
        pixmap,
        Vec2::new(cx, top + 34.0 * s),
        13.0 * s,
        alpha(Color::rgb(255, 228, 160), a),
    );
    circle(
        pixmap,
        Vec2::new(cx, top + 34.0 * s),
        74.0 * s,
        Color::rgba(255, 224, 160, (40.0 * a) as u8),
    );
}

/// Canteiro: betoneira girando, carrinho, pilha de tijolos que
/// diminui, sacos de cimento e tábuas. Some quando a casa fica pronta.
fn draw_site_tools(pixmap: &mut Pixmap, house: &HouseSite, offset: Vec2, time: f32) {
    let finish = house.finish_frac();
    let tool_a = 1.0 - finish;
    if tool_a <= 0.02 {
        return;
    }
    let s = house.scale;
    let gy = house.ground_y + offset.y;
    let left = house.wall_left() + offset.x;
    let right = house.wall_right() + offset.x;

    // Betoneira à esquerda: tambor inclinado girando com boca escura.
    let mx = left - 128.0 * s;
    let my = gy - 52.0 * s;
    line(
        pixmap,
        Vec2::new(mx - 26.0 * s, gy),
        Vec2::new(mx, my + 18.0 * s),
        5.0 * s,
        alpha(Color::rgb(70, 72, 84), tool_a),
    );
    line(
        pixmap,
        Vec2::new(mx + 30.0 * s, gy),
        Vec2::new(mx, my + 18.0 * s),
        5.0 * s,
        alpha(Color::rgb(70, 72, 84), tool_a),
    );
    circle(
        pixmap,
        Vec2::new(mx + 34.0 * s, gy - 10.0 * s),
        11.0 * s,
        alpha(Color::rgb(34, 34, 42), tool_a),
    );
    circle(
        pixmap,
        Vec2::new(mx, my),
        40.0 * s,
        alpha(Color::rgb(232, 140, 40), tool_a),
    );
    circle(
        pixmap,
        Vec2::new(mx, my),
        40.0 * s,
        alpha(Color::rgba(0, 0, 0, 0), tool_a),
    );
    // Faixas do tambor mostrando a rotação.
    for i in 0..3 {
        let ang = house.mixer_angle + i as f32 * std::f32::consts::TAU / 3.0;
        let p = Vec2::new(mx + ang.cos() * 30.0 * s, my + ang.sin() * 30.0 * s);
        circle(pixmap, p, 7.0 * s, alpha(Color::rgb(186, 104, 26), tool_a));
    }
    circle(
        pixmap,
        Vec2::new(mx + 16.0 * s, my - 22.0 * s),
        17.0 * s,
        alpha(Color::rgb(52, 48, 46), tool_a),
    );
    circle(
        pixmap,
        Vec2::new(mx + 16.0 * s, my - 22.0 * s),
        12.0 * s,
        alpha(Color::rgb(150, 146, 140), tool_a),
    );

    // Carrinho de mão com argamassa.
    let wx = left - 222.0 * s;
    poly(
        pixmap,
        &[
            (wx - 34.0 * s, gy - 34.0 * s),
            (wx + 36.0 * s, gy - 34.0 * s),
            (wx + 24.0 * s, gy - 14.0 * s),
            (wx - 22.0 * s, gy - 14.0 * s),
        ],
        alpha(Color::rgb(64, 140, 84), tool_a),
    );
    rect(
        pixmap,
        wx - 30.0 * s,
        gy - 40.0 * s,
        62.0 * s,
        8.0 * s,
        alpha(Color::rgb(176, 170, 158), tool_a),
    );
    circle(
        pixmap,
        Vec2::new(wx + 28.0 * s, gy - 9.0 * s),
        9.0 * s,
        alpha(Color::rgb(34, 34, 42), tool_a),
    );
    line(
        pixmap,
        Vec2::new(wx - 30.0 * s, gy - 30.0 * s),
        Vec2::new(wx - 52.0 * s, gy - 20.0 * s),
        4.0 * s,
        alpha(Color::rgb(90, 64, 40), tool_a),
    );

    // Pilha de tijolos à direita diminuindo conforme a parede sobe.
    let remaining = house.materials_remaining();
    let pile_rows = (remaining * 6.0).ceil() as usize;
    let px = right + 138.0 * s;
    for row in 0..pile_rows.min(6) {
        let cols = 4usize.saturating_sub(row / 3);
        for col in 0..cols {
            let x = px + col as f32 * 38.0 * s + (row % 2) as f32 * 10.0 * s;
            let y = gy - (row as f32 + 1.0) * 17.0 * s;
            rect(
                pixmap,
                x,
                y,
                35.0 * s,
                14.0 * s,
                alpha(brick_color((row * 13 + col * 7) as u32), tool_a),
            );
        }
    }
    // Sacos de cimento e tábuas encostadas.
    for i in 0..3 {
        let x = right + 158.0 * s + (i % 2) as f32 * 46.0 * s;
        let y = gy - 20.0 * s - (i / 2) as f32 * 19.0 * s;
        rect(
            pixmap,
            x,
            y,
            44.0 * s,
            19.0 * s,
            alpha(Color::rgb(196, 188, 172), tool_a),
        );
        rect(
            pixmap,
            x + 6.0 * s,
            y + 6.0 * s,
            32.0 * s,
            6.0 * s,
            alpha(Color::rgb(120, 130, 150), tool_a),
        );
    }
    for i in 0..3 {
        let x = left - 292.0 * s + i as f32 * 12.0 * s;
        line(
            pixmap,
            Vec2::new(x, gy),
            Vec2::new(x + 34.0 * s, gy - 96.0 * s),
            8.0 * s,
            alpha(Color::rgb(166, 120, 74), tool_a),
        );
    }
    let _ = time;
}

/// Moldura da fachada por cima dos personagens no corte transversal:
/// pilares laterais e viga do beiral vendem a profundidade (quem
/// está dentro fica atrás da moldura, não colado no fundo).
pub fn draw_house_front(pixmap: &mut Pixmap, house: &HouseSite, offset: Vec2) {
    if !house.active || house.reveal <= 0.02 {
        return;
    }
    let s = house.scale;
    let left = house.wall_left() + offset.x;
    let right = house.wall_right() + offset.x;
    let bottom = house.wall_bottom() + offset.y;
    let top = house.wall_top() + offset.y;
    let a = house.reveal.clamp(0.0, 1.0);
    let pillar = alpha(Color::rgb(222, 198, 168), a);
    rect(pixmap, left - 4.0 * s, top, 20.0 * s, bottom - top, pillar);
    rect(
        pixmap,
        right - 16.0 * s,
        top,
        20.0 * s,
        bottom - top,
        pillar,
    );
    rect(
        pixmap,
        left - 4.0 * s,
        top - 6.0 * s,
        right - left + 8.0 * s,
        16.0 * s,
        alpha(Color::rgb(200, 174, 140), a),
    );
    // Sombra interna nas bordas do corte.
    rect(
        pixmap,
        left + 16.0 * s,
        top + 10.0 * s,
        10.0 * s,
        bottom - top - 10.0 * s,
        Color::rgba(60, 40, 30, (46.0 * a) as u8),
    );
    rect(
        pixmap,
        right - 26.0 * s,
        top + 10.0 * s,
        10.0 * s,
        bottom - top - 10.0 * s,
        Color::rgba(60, 40, 30, (46.0 * a) as u8),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn built(seconds: f32) -> HouseSite {
        let mut h = HouseSite::new(1280.0, 576.0, 1.0);
        h.start_build(640.0, seconds);
        h
    }

    #[test]
    fn obra_avanca_por_etapas_tijolo_a_tijolo() {
        let mut h = built(10.0);
        assert_eq!(h.stage(), BuildStage::Foundation);
        assert_eq!(h.bricks_placed(), 0);
        assert!(
            h.bricks_total() > 100,
            "parede com poucos tijolos: {}",
            h.bricks_total()
        );
        // Fundação primeiro: nenhum tijolo antes de 12% da obra.
        for _ in 0..10 {
            h.step(0.1);
        }
        assert_eq!(h.bricks_placed(), 0, "tijolo antes da fundação");
        // Parede sobe monotonicamente, tijolo a tijolo.
        let mut last = 0usize;
        let mut saw_partial = false;
        for _ in 0..54 {
            h.step(0.1);
            let placed = h.bricks_placed();
            assert!(placed >= last, "tijolos sumiram: {last} -> {placed}");
            if placed > 0 && placed < h.bricks_total() {
                saw_partial = true;
            }
            last = placed;
        }
        assert!(saw_partial, "parede nunca esteve parcial");
        assert_eq!(h.bricks_placed(), h.bricks_total());
        assert!(h.materials_remaining() < 0.05, "pilha não diminuiu");
        // Telhado só depois das vigas; casa pronta no fim.
        assert!(h.tiles_placed() < h.tiles_total());
        for _ in 0..46 {
            h.step(0.1);
        }
        assert!(h.is_done());
        assert_eq!(h.stage(), BuildStage::Done);
        assert_eq!(h.tiles_placed(), h.tiles_total());
        assert!(h.take_completed(), "conclusão não sinalizada");
        assert!(!h.take_completed(), "conclusão repetida");
    }

    #[test]
    fn betoneira_gira_e_para_com_a_obra() {
        let mut h = built(4.0);
        h.step(0.5);
        let angle = h.mixer_angle;
        assert!(angle > 2.0, "betoneira parada: {angle}");
        for _ in 0..40 {
            h.step(0.1);
        }
        assert!(h.is_done());
        let stopped = h.mixer_angle;
        h.step(0.5);
        assert_eq!(h.mixer_angle, stopped, "betoneira girou depois da obra");
    }

    #[test]
    fn casa_pronta_eh_destrutivel_e_pecas_caem() {
        let mut h = built(2.0);
        for _ in 0..30 {
            h.step(0.1);
        }
        assert!(h.is_done());
        assert!((h.integrity() - 1.0).abs() < 1e-6);
        let report = h.apply_blast(Vec2::new(520.0, 470.0), 260.0, 2.6);
        assert!(report.any());
        assert!(
            report.bricks_broken > 5,
            "poucos tijolos quebrados: {}",
            report.bricks_broken
        );
        assert!(
            h.integrity() < 0.92,
            "integridade não caiu: {}",
            h.integrity()
        );
        assert!(!h.pieces.is_empty(), "sem peças voando");
        // Peças caem, quicam e repousam no chão.
        for _ in 0..80 {
            h.step(0.05);
        }
        assert!(h.pieces.iter().all(|p| p.settled), "peça nunca repousou");
        assert!(
            h.pieces.iter().all(|p| p.pos.y <= h.ground_y),
            "peça atravessou o chão"
        );
        // Soco fraco só racha, não derruba a parede.
        let mut h2 = built(2.0);
        for _ in 0..30 {
            h2.step(0.1);
        }
        let weak = h2.apply_impact(Vec2::new(470.0, 500.0), 0.45, 1.0);
        assert!(weak.bricks_broken <= 2, "soco derrubou tijolos demais");
        assert!(h2.integrity() < 1.0 && h2.integrity() > 0.95);
    }

    #[test]
    fn entrar_abre_porta_e_revela_interior() {
        let mut h = built(2.0);
        for _ in 0..30 {
            h.step(0.1);
        }
        assert_eq!(h.reveal, 0.0);
        h.enter();
        for _ in 0..40 {
            h.step(0.05);
        }
        assert!(h.reveal > 0.9, "interior não revelou: {}", h.reveal);
        assert!(h.door_open > 0.95, "porta não abriu: {}", h.door_open);
        h.exit();
        for _ in 0..40 {
            h.step(0.05);
        }
        assert!(h.reveal < 0.1, "fachada não voltou: {}", h.reveal);
        assert!(h.door_open < 0.05);
    }

    #[test]
    fn pedreiro_assenta_so_no_fim_do_ciclo() {
        let mut h = HouseSite::new(1280.0, 576.0, 1.0);
        h.start_manual_wall(700.0, 3.0);
        assert_eq!(h.bricks_laid_by_hand, 0);
        assert_eq!(h.bricks_placed(), 0, "parede nasceu sem ele assentar");
        // Tempo passando sem ele andar não levanta parede nenhuma.
        for _ in 0..240 {
            h.mason_step(1.0 / 24.0, 100.0);
            h.step(1.0 / 24.0);
        }
        assert_eq!(h.bricks_laid_by_hand, 0, "parede subiu como poder");
        // Ele executa o ciclo: vai a cada ponto que o comando manda.
        let mut actor_x = 100.0f32;
        let mut phases = Vec::new();
        for _ in 0..24 * 30 {
            let cmd = h.mason_step(1.0 / 24.0, actor_x);
            if phases.last() != Some(&h.mason_phase) {
                phases.push(h.mason_phase);
            }
            let dx = cmd.target_x - actor_x;
            actor_x += dx.clamp(-11.0, 11.0);
            if h.bricks_laid_by_hand >= 3 {
                break;
            }
        }
        assert!(
            h.bricks_laid_by_hand >= 3,
            "não assentou: {}",
            h.bricks_laid_by_hand
        );
        assert_eq!(h.bricks_placed(), h.bricks_laid_by_hand);
        for expected in [
            MasonPhase::PickBrick,
            MasonPhase::ScoopMortar,
            MasonPhase::SpreadMortar,
            MasonPhase::PlaceBrick,
            MasonPhase::TapBrick,
            MasonPhase::CheckLevel,
        ] {
            assert!(
                phases.contains(&expected),
                "fase {expected:?} não aconteceu: {phases:?}"
            );
        }
    }

    #[test]
    fn pedreiro_sobe_andaime_e_pausa_para_agua() {
        let mut h = HouseSite::new(1280.0, 576.0, 1.0);
        h.start_manual_wall_rows(760.0, 1.6, 7);
        assert!(
            h.scaffold_height() > 40.0,
            "parede alta pede andaime: {}",
            h.scaffold_height()
        );
        let mut actor_x = 120.0f32;
        let (mut climbed, mut drank, mut on_deck, mut cart) = (false, false, false, false);
        for _ in 0..24 * 90 {
            let cmd = h.mason_step(1.0 / 24.0, actor_x);
            climbed |= h.mason_phase == MasonPhase::ClimbScaffold;
            drank |= h.mason_phase == MasonPhase::DrinkWater;
            on_deck |= cmd.support_y.is_finite() && cmd.support_y < h.ground_y - 40.0;
            cart |= cmd.pushing_cart;
            let dx = cmd.target_x - actor_x;
            actor_x += dx.clamp(-12.0, 12.0);
            if drank && h.fatigue < 0.2 && climbed {
                break;
            }
        }
        assert!(climbed, "não subiu o andaime");
        assert!(on_deck, "não trabalhou sobre o tablado");
        assert!(drank, "cansaço não levou à pausa para água");
        assert!(cart, "carrinho de mão nunca foi empurrado");
    }

    #[test]
    fn obra_eh_deterministica() {
        let mut a = built(10.0);
        let mut b = built(10.0);
        for _ in 0..73 {
            a.step(1.0 / 24.0);
            b.step(1.0 / 24.0);
        }
        assert_eq!(a.progress, b.progress);
        assert_eq!(a.bricks_placed(), b.bricks_placed());
        assert_eq!(a.tiles_placed(), b.tiles_placed());
        assert_eq!(a.mixer_angle, b.mixer_angle);
    }
}
