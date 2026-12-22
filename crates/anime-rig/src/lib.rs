use anime_core::{
    ease_in_out, solve_ik_2bone, ClothMesh, Color, Spring1D, Vec2, VerletChain, Viseme, GRAVITY,
};

/// Tempo de agachamento (antecipação) antes de o pulo sair do chão.
pub const JUMP_ANTICIPATION: f32 = 0.10;

/// Gravidade assimétrica de anime/plataforma: subida mais leve, um
/// instante de suspensão no ápice e descida decidida. A altura do pulo
/// fica parecida com a histórica; o que muda é o ritmo (sobe, paira,
/// cai rápido), que é o que o olho lê como "peso".
pub fn gravity_for(vel_y: f32) -> f32 {
    if vel_y < -80.0 {
        GRAVITY * 0.85
    } else if vel_y > 80.0 {
        GRAVITY * 1.45
    } else {
        GRAVITY * 0.60
    }
}

/// Velocidade terminal: queda longa não vira teleporte nem squash absurdo.
pub const TERMINAL_VELOCITY: f32 = 1450.0;

/// Parâmetros do ciclo de passada em função da velocidade real.
/// Devolve (amplitude da passada, altura do pé, balanço do braço,
/// inclinação do tronco, bob do quadril), já escalados por `s`.
/// Amarrar amplitude/fase à velocidade é o que evita o pé "patinar":
/// a fase avança pela distância percorrida, não pelo relógio.
fn gait_params(action: Action, speed: f32, s: f32) -> (f32, f32, f32, f32, f32) {
    match action {
        Action::Run => {
            let ratio = (speed / 380.0).clamp(0.25, 1.5);
            (
                (40.0 + 26.0 * ratio) * s,
                (26.0 + 30.0 * ratio) * s,
                (30.0 + 24.0 * ratio) * s,
                (0.16 + 0.20 * ratio).min(0.44),
                (8.0 + 12.0 * ratio) * s,
            )
        }
        _ => {
            let ratio = (speed / 105.0).clamp(0.25, 1.8);
            (
                (28.0 + 17.0 * ratio) * s,
                (12.0 + 16.0 * ratio) * s,
                (16.0 + 18.0 * ratio) * s,
                0.03 + 0.055 * ratio,
                (3.0 + 5.0 * ratio) * s,
            )
        }
    }
}

fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Ease-out cúbico: arranque rápido, chegada suave (golpes).
fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum VisualStyle {
    #[default]
    AnimeShonen,
    Cartoon2D,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Action {
    #[default]
    Idle,
    Walk,
    Run,
    Jump,
    Punch,
    Kick,
    Dodge,
    HitReact,
    PowerUp,
    Sit,
    Wave,
    Crouch,
    /// Construir: martela/assenta tijolo em ciclo, tronco inclinado
    /// para a parede, mão de trás segurando o próximo tijolo.
    Build,
    /// Dirigir: sentado, mãos no volante, pés nos pedais, corpo
    /// balançando leve com o carro.
    Drive,
    /// Nocauteado (item 12): HP zerado, corpo caído no chão com
    /// estrelas girando; nenhuma outra ação sai daqui até acordar
    /// sozinho (recuperação) ou ser revivido pelo roteiro.
    KnockedOut,
    /// Agarrar (P2): abaixa e estica os braços para pegar o
    /// objeto físico da frente (evento `physics` Grab).
    Grab,
    /// Carregar (P2): parado segurando o objeto com as duas
    /// mãos; peso inclina o tronco e abaixa o quadril. Andar/
    /// correr carregando usa Walk/Run (braços seguram igual).
    Carry,
    /// Arremessar (P2): arma o braço para trás e lança para a
    /// frente/cima (evento `physics` Throw solta o objeto).
    Throw,
    /// Disparar energia (P6): carrega nas duas mãos juntas e
    /// solta a esfera para a frente (evento `projectile` Fire).
    Blast,
    /// Escudo de energia (P6): braços cruzados à frente do
    /// peito segurando a bolha que reflete projéteis.
    Shield,
    /// Escalar (P2): sobe/desce parede ou fachada com mãos e pés
    /// alternados agarrando a superfície; `move_vy` do roteiro
    /// manda a velocidade (negativo sobe, positivo desce) e a
    /// gravidade fica suspensa enquanto escala. Trocar de ação
    /// no alto = soltar a parede e cair.
    Climb,
}

/// Âncora do objeto carregado (P2): centro do corpo nas mãos,
/// à frente do peito. `half` é a meia-extensão do objeto já na
/// escala do mundo; `s` é a escala do personagem. Rig (mãos) e
/// render (posição do corpo) usam a mesma fórmula.
pub fn carry_anchor(pos: Vec2, facing: f32, half: Vec2, s: f32) -> Vec2 {
    Vec2::new(
        pos.x + facing * (30.0 * s + half.x * 0.55),
        pos.y - (94.0 * s + half.y * 0.38),
    )
}

/// Resultado de um dano aplicado (item 12): quanto entrou de
/// verdade, HP restante e se este golpe derrubou (KO).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DamageReport {
    pub applied: f32,
    pub hp_after: f32,
    pub knocked_out_now: bool,
}

impl DamageReport {
    pub fn any(&self) -> bool {
        self.applied > 0.001
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterConfig {
    pub id: String,
    pub name: String,
    pub style: VisualStyle,
    pub skin: Color,
    pub hair: Color,
    pub outfit_primary: Color,
    pub outfit_secondary: Color,
    pub eye_color: Color,
    pub aura_color: Color,
    pub height_scale: f32,
    pub has_cape: bool,
}

impl CharacterConfig {
    pub fn shonen_hero(id: &str, name: &str) -> Self {
        Self {
            id: id.to_string(),
            name: name.to_string(),
            style: VisualStyle::AnimeShonen,
            skin: Color::rgb(245, 206, 178),
            hair: Color::rgb(30, 35, 58),
            outfit_primary: Color::rgb(230, 75, 45),
            outfit_secondary: Color::rgb(35, 55, 110),
            eye_color: Color::rgb(40, 140, 235),
            aura_color: Color::rgba(80, 195, 255, 170),
            height_scale: 1.0,
            has_cape: true,
        }
    }

    pub fn shonen_rival(id: &str, name: &str) -> Self {
        Self {
            id: id.to_string(),
            name: name.to_string(),
            style: VisualStyle::AnimeShonen,
            skin: Color::rgb(240, 205, 185),
            hair: Color::rgb(225, 225, 240),
            outfit_primary: Color::rgb(65, 38, 125),
            outfit_secondary: Color::rgb(25, 25, 40),
            eye_color: Color::rgb(225, 55, 65),
            aura_color: Color::rgba(195, 70, 255, 175),
            height_scale: 1.03,
            has_cape: true,
        }
    }

    pub fn cartoon_classic(id: &str, name: &str) -> Self {
        Self {
            id: id.to_string(),
            name: name.to_string(),
            style: VisualStyle::Cartoon2D,
            skin: Color::rgb(255, 217, 65),
            hair: Color::rgb(65, 42, 24),
            outfit_primary: Color::rgb(60, 165, 235),
            outfit_secondary: Color::rgb(45, 70, 110),
            eye_color: Color::rgb(20, 20, 20),
            aura_color: Color::rgba(255, 230, 80, 150),
            height_scale: 0.96,
            has_cape: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Pose {
    pub hip: Vec2,
    pub shoulder: Vec2,
    pub head: Vec2,
    pub torso_angle: f32,
    pub head_angle: f32,
    pub left_elbow: Vec2,
    pub left_hand: Vec2,
    pub right_elbow: Vec2,
    pub right_hand: Vec2,
    pub left_knee: Vec2,
    pub left_foot: Vec2,
    pub right_knee: Vec2,
    pub right_foot: Vec2,
    pub scale_x: f32,
    pub scale_y: f32,
    pub blink: f32,
    pub viseme: Viseme,
    pub smear_active: bool,
    pub smear_from: Vec2,
    pub smear_to: Vec2,
    pub impact_triggered: bool,
    pub aura_intensity: f32,
}

impl Pose {
    /// Desloca todas as articulações (billboard 3D: a pose
    /// acompanha a posição projetada, senão o corpo descola).
    pub fn translate(&mut self, d: Vec2) {
        for j in [
            &mut self.hip,
            &mut self.shoulder,
            &mut self.head,
            &mut self.left_elbow,
            &mut self.left_hand,
            &mut self.right_elbow,
            &mut self.right_hand,
            &mut self.left_knee,
            &mut self.left_foot,
            &mut self.right_knee,
            &mut self.right_foot,
            &mut self.smear_from,
            &mut self.smear_to,
        ] {
            *j += d;
        }
    }

    /// Interpola as articulações/escalas entre duas poses. Sinais de evento
    /// (impacto, smear, aura, piscada, visema) vêm da pose de destino:
    /// blend é só geometria, nunca atrasa um impacto.
    pub fn lerp(&self, other: &Pose, t: f32) -> Pose {
        Pose {
            hip: self.hip.lerp(other.hip, t),
            shoulder: self.shoulder.lerp(other.shoulder, t),
            head: self.head.lerp(other.head, t),
            torso_angle: lerp_f32(self.torso_angle, other.torso_angle, t),
            head_angle: lerp_f32(self.head_angle, other.head_angle, t),
            left_elbow: self.left_elbow.lerp(other.left_elbow, t),
            left_hand: self.left_hand.lerp(other.left_hand, t),
            right_elbow: self.right_elbow.lerp(other.right_elbow, t),
            right_hand: self.right_hand.lerp(other.right_hand, t),
            left_knee: self.left_knee.lerp(other.left_knee, t),
            left_foot: self.left_foot.lerp(other.left_foot, t),
            right_knee: self.right_knee.lerp(other.right_knee, t),
            right_foot: self.right_foot.lerp(other.right_foot, t),
            // Escala vem da mola de squash, que já é contínua; blendá-la
            // diluiria o squash de pouso/lançamento.
            scale_x: other.scale_x,
            scale_y: other.scale_y,
            blink: other.blink,
            viseme: other.viseme,
            smear_active: other.smear_active,
            smear_from: other.smear_from,
            smear_to: other.smear_to,
            impact_triggered: other.impact_triggered,
            aura_intensity: other.aura_intensity,
        }
    }

    /// Desloca a pose inteira (reancorar a pose anterior na posição atual
    /// do ator durante o blend, para os membros não ficarem para trás).
    pub fn translated(&self, delta: Vec2) -> Pose {
        let mut p = self.clone();
        for v in [
            &mut p.hip,
            &mut p.shoulder,
            &mut p.head,
            &mut p.left_elbow,
            &mut p.left_hand,
            &mut p.right_elbow,
            &mut p.right_hand,
            &mut p.left_knee,
            &mut p.left_foot,
            &mut p.right_knee,
            &mut p.right_foot,
            &mut p.smear_from,
            &mut p.smear_to,
        ] {
            *v += delta;
        }
        p
    }
}

#[derive(Debug, Clone)]
pub struct CharacterState {
    pub config: CharacterConfig,
    pub pos: Vec2,
    pub vel: Vec2,
    pub facing: f32, // 1.0 = right, -1.0 = left
    pub action: Action,
    pub action_time: f32,
    pub grounded: bool,
    pub ground_y: f32,
    pub viseme: Viseme,
    pub aura_level: f32,
    pub blink_timer: f32,
    pub blink_amount: f32,
    pub squash_spring: Spring1D,
    pub hair_chain: VerletChain,
    pub cape_chain: VerletChain,
    /// Capa como malha de pano (rodada 34): grade Verlet presa nos
    /// dois ombros; a cadeia antiga segue para compatibilidade.
    pub cape_cloth: ClothMesh,
    /// Dano acumulado normalizado 0..=1 (= 1 - hp/max_hp).
    pub damage: f32,
    /// Vida atual/máxima (item 12). Soco ~12, chute ~22, explosão
    /// proporcional à força/distância, queda brutal machuca.
    pub hp: f32,
    pub max_hp: f32,
    /// Segundos restantes de KO (0 = acordado).
    pub ko_timer: f32,
    /// Tempo desde o último dano: a regeneração só começa depois
    /// de 3 s sem apanhar (PowerUp acelera muito).
    pub time_since_damage: f32,
    pub bruises: u32,
    pub scratches: u32,
    pub left_arm_intact: bool,
    pub right_arm_intact: bool,
    pub left_leg_intact: bool,
    pub right_leg_intact: bool,
    pub pose: Pose,
    /// Massa do objeto carregado (P2; 0 = mãos livres). Quem
    /// simula injeta a cada tick a partir do mundo físico: o
    /// peso inclina/abaixa a pose, freia a corrida (render) e
    /// encurta o pulo.
    pub carry_mass: f32,
    /// Meia-extensão do objeto carregado em px da escala 1
    /// (mãos nos cantos de baixo dele).
    pub carry_half: Vec2,
    /// Velocidade vertical de escalada em px/s (P2, ação Climb):
    /// negativo sobe, positivo desce. Quem simula injeta do
    /// `move_vy` do roteiro; padrão sobe devagar.
    pub climb_vy: f32,
    /// Ângulo do corpo inteiro no ragdoll (P2): lançado/KO no ar
    /// gira com inércia e os membros balançam soltos; ao pousar
    /// o ângulo assenta de volta a zero (KO cai na pose caída).
    pub body_angle: f32,
    pub body_ang_vel: f32,
    impact_fired: bool,
    pending_impact: bool,
    /// Pose de onde o blend de transição parte (snapshot ao trocar de ação).
    blend_from: Option<Pose>,
    blend_from_pos: Vec2,
    blend_time: f32,
    blend_duration: f32,
    /// Pulo já saiu do chão nesta disparo (antecipação concluída).
    jump_launched: bool,
    /// Fase do ciclo de caminhada/corrida, avançada pela distância
    /// percorrida (não pelo tempo): pé plantado não patina.
    pub gait_phase: f32,
    /// Vento do cenário (preset de clima), em px/s² de aceleração;
    /// quem simula injeta a cada tick. Zero = ar parado.
    pub scene_wind: Vec2,
    /// Escala de gravidade do ambiente (E1/E4): 1 na rua, ~0.16 na
    /// Lua, ~0.04 no espaço. Quem simula injeta a cada tick a
    /// partir da altitude; padrão 1 reproduz o histórico.
    pub gravity_scale: f32,
    /// Terreno sob os pés (P7/P8): quem simula injeta a cada tick
    /// a partir das zonas de água/gelo/lama. Tração 1 = rua seca,
    /// ~0,1 gelo (desliza), ~2,6 lama (prende); velocidade é a
    /// fração do roteiro que o terreno deixa andar; afundamento
    /// abaixa o corpo na lama; submersão 0..=1 é a água no corpo
    /// (arrasto e empuxo). Padrões = chão normal histórico.
    pub terrain_traction: f32,
    pub terrain_speed_factor: f32,
    pub terrain_sink: f32,
    /// Suor/cansaço 0..=1 (pedreiro): gotas e camisa molhada.
    pub sweat: f32,
    pub water_submersion: f32,
    /// Velocidade horizontal que o roteiro pediu (Walk/Run): o
    /// terreno decide quão rápido o corpo chega nela — no gelo
    /// acelera e freia deslizando, na lama nunca chega. NaN =
    /// sem comando (velocidade manual, comportamento histórico).
    pub desired_vx: f32,
    /// Plataforma móvel sob os pés (P8): topo que sustenta acima
    /// do chão e velocidade dela — quem simula injeta a cada
    /// frame; `f32::INFINITY` = sem plataforma (chão normal).
    /// Quem está em cima é carregado pela velocidade dela.
    pub support_y: f32,
    pub support_vel: Vec2,
    /// Plano de profundidade (K3): 0 = fundo (menor, mais alto no
    /// chão, com névoa/desfoque), 0,5 = plano histórico, 1 = frente
    /// (maior, mais baixo). `depth_target` é para onde o roteiro
    /// mandou andar; `depth` persegue suave, sem teleporte.
    pub depth: f32,
    pub depth_target: f32,
    /// Relógio próprio para as rajadas do vento (determinístico).
    wind_time: f32,
}

impl CharacterState {
    pub fn new(config: CharacterConfig, pos: Vec2, facing: f32, ground_y: f32) -> Self {
        let hair_chain = VerletChain::new(pos + Vec2::new(0.0, -180.0), 5, 14.0, 0.75);
        let cape_chain = VerletChain::new(pos + Vec2::new(0.0, -135.0), 6, 18.0, 1.05);
        let mut cape_cloth = ClothMesh::new(pos + Vec2::new(0.0, -135.0), 7, 8, 4.3, 15.0);
        // Capa pesada: gravidade forte mantém a barra abaixo dos
        // ombros mesmo correndo (não lê como asa, rodada 35).
        cape_cloth.gravity_scale = 2.6;
        let mut s = Self {
            config,
            pos,
            vel: Vec2::ZERO,
            facing: if facing >= 0.0 { 1.0 } else { -1.0 },
            action: Action::Idle,
            action_time: 0.0,
            grounded: true,
            ground_y,
            viseme: Viseme::Closed,
            aura_level: 0.0,
            blink_timer: 2.2,
            blink_amount: 0.0,
            damage: 0.0,
            hp: 100.0,
            max_hp: 100.0,
            ko_timer: 0.0,
            time_since_damage: 99.0,
            bruises: 0,
            scratches: 0,
            left_arm_intact: true,
            right_arm_intact: true,
            left_leg_intact: true,
            right_leg_intact: true,
            squash_spring: Spring1D::new(1.0, 220.0, 14.0),
            hair_chain,
            cape_chain,
            cape_cloth,
            pose: Pose {
                hip: pos,
                shoulder: pos,
                head: pos,
                torso_angle: 0.0,
                head_angle: 0.0,
                left_elbow: pos,
                left_hand: pos,
                right_elbow: pos,
                right_hand: pos,
                left_knee: pos,
                left_foot: pos,
                right_knee: pos,
                right_foot: pos,
                scale_x: 1.0,
                scale_y: 1.0,
                blink: 0.0,
                viseme: Viseme::Closed,
                smear_active: false,
                smear_from: pos,
                smear_to: pos,
                impact_triggered: false,
                aura_intensity: 0.0,
            },
            carry_mass: 0.0,
            carry_half: Vec2::ZERO,
            climb_vy: -95.0,
            body_angle: 0.0,
            body_ang_vel: 0.0,
            impact_fired: false,
            pending_impact: false,
            blend_from: None,
            blend_from_pos: pos,
            blend_time: 0.0,
            blend_duration: 0.0,
            jump_launched: false,
            gait_phase: 0.0,
            scene_wind: Vec2::ZERO,
            gravity_scale: 1.0,
            terrain_traction: 1.0,
            terrain_speed_factor: 1.0,
            terrain_sink: 0.0,
            sweat: 0.0,
            water_submersion: 0.0,
            desired_vx: f32::NAN,
            support_y: f32::INFINITY,
            support_vel: Vec2::ZERO,
            depth: 0.5,
            depth_target: 0.5,
            wind_time: 0.0,
        };
        s.update_pose(0.0);
        s
    }

    pub fn hp_fraction(&self) -> f32 {
        if self.max_hp > 0.0 {
            (self.hp / self.max_hp).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    pub fn is_ko(&self) -> bool {
        self.hp <= 0.0
    }

    /// Sincroniza os campos derivados do HP: `damage` normalizado
    /// e membros "inteiros" viram machucados conforme a vida cai
    /// (braço direito <65%, esquerdo <50%, perna direita <35%,
    /// esquerda <20%) e voltam ao curar acima do limiar.
    fn sync_health_fields(&mut self) {
        let frac = self.hp_fraction();
        self.damage = 1.0 - frac;
        self.right_arm_intact = frac >= 0.65;
        self.left_arm_intact = frac >= 0.50;
        self.right_leg_intact = frac >= 0.35;
        self.left_leg_intact = frac >= 0.20;
    }

    /// Aplica dano de verdade (item 12): HP cai, hematoma/arranhão
    /// aparecem conforme a força, a reação e o empurrão são
    /// proporcionais ao golpe e HP zerado derruba em KO caído.
    /// Quem já está no KO não apanha mais (sem bater em caído) e
    /// valor inválido/não-positivo é ignorado.
    pub fn apply_damage(&mut self, amount: f32, impulse: Vec2) -> DamageReport {
        if !amount.is_finite() || amount <= 0.0 || self.is_ko() {
            return DamageReport {
                applied: 0.0,
                hp_after: self.hp,
                knocked_out_now: false,
            };
        }
        let applied = amount.min(self.hp);
        self.hp -= applied;
        self.time_since_damage = 0.0;
        if applied >= 8.0 {
            self.bruises = (self.bruises + 1).min(12);
        }
        if applied >= 18.0 {
            self.scratches = (self.scratches + 1).min(12);
        }
        self.sync_health_fields();
        // Empurrão proporcional: golpe de 12 = impulso cheio,
        // chute de 22 lança ~1,8x, toque leve mal move.
        let scale = (applied / 12.0).clamp(0.35, 2.2);
        self.vel.x = impulse.x * scale;
        if impulse.y != 0.0 {
            self.vel.y = impulse.y * scale;
            self.grounded = false;
        }
        self.squash_spring.value = (1.0 - applied / 55.0).clamp(0.62, 0.92);
        self.squash_spring.velocity = 0.0;
        // Ragdoll (P2): golpe que lança gira o corpo inteiro com
        // inércia — quanto maior o impulso, mais rápido o giro;
        // KO lançado gira mais (corpo mole, sem se segurar).
        if impulse.y != 0.0 || impulse.x.abs() > 240.0 {
            let spin = (impulse.x / 420.0).clamp(-2.4, 2.4);
            self.body_ang_vel = spin * if self.hp <= 0.0 { 1.5 } else { 1.0 };
        }
        let knocked_out_now = self.hp <= 0.0;
        if knocked_out_now {
            self.ko_timer = 4.5;
            self.set_action(Action::KnockedOut);
        } else {
            self.set_action(Action::HitReact);
        }
        DamageReport {
            applied,
            hp_after: self.hp,
            knocked_out_now,
        }
    }

    /// Cura HP (sem passar do máximo); hematomas somem aos poucos
    /// conforme a vida volta. Não acorda quem está em KO — para
    /// isso existe `revive`. Devolve quanto curou de verdade.
    pub fn heal(&mut self, amount: f32) -> f32 {
        if !amount.is_finite() || amount <= 0.0 || self.is_ko() {
            return 0.0;
        }
        let healed = amount.min(self.max_hp - self.hp).max(0.0);
        self.hp += healed;
        if self.hp_fraction() > 0.75 {
            self.bruises = self.bruises.saturating_sub(1);
        }
        if self.hp_fraction() > 0.9 {
            self.scratches = self.scratches.saturating_sub(1);
        }
        self.sync_health_fields();
        healed
    }

    /// Revive do KO (ou levanta quem estiver caído) com o HP dado,
    /// limitado a 1..=max_hp, já agachado se recuperando.
    pub fn revive(&mut self, hp: f32) -> bool {
        if !hp.is_finite() {
            return false;
        }
        let was_ko = self.is_ko();
        self.hp = hp.clamp(1.0, self.max_hp);
        self.ko_timer = 0.0;
        self.time_since_damage = 3.0;
        self.sync_health_fields();
        if was_ko {
            self.set_action(Action::Crouch);
        }
        was_ko
    }

    pub fn set_action(&mut self, action: Action) {
        // KO é estado travado: roteiro/golpe não levanta quem caiu;
        // só a recuperação automática ou `revive` acordam.
        if self.is_ko() && action != Action::KnockedOut {
            return;
        }
        // Blend de transição: parte da pose exibida agora, sem corte seco
        // de membros. Golpes/reação blendam rápido para não amolecer o
        // impacto; posturas blendam mais devagar.
        self.blend_from = Some(self.pose.clone());
        self.blend_from_pos = self.pos;
        self.blend_time = 0.0;
        self.blend_duration = match action {
            Action::Punch
            | Action::Kick
            | Action::Dodge
            | Action::HitReact
            | Action::Throw
            | Action::Blast => 0.09,
            Action::KnockedOut => 0.35,
            Action::Jump => 0.10,
            _ => 0.18,
        };
        // Sempre (re)dispara: repetir a mesma ação reinicia o relógio e o impacto.
        self.action = action;
        self.action_time = 0.0;
        self.impact_fired = false;
        self.pending_impact = false;
        // Pulo não sai na hora: primeiro agacha (antecipação em
        // step_physics/update_pose); no ar, redisparar não dá pulo duplo.
        self.jump_launched = !self.grounded;
        if action == Action::Climb {
            // Agarra a parede: sai do chão sem gravidade, na
            // velocidade de escalada mandada pelo roteiro.
            self.grounded = false;
            self.vel.x = 0.0;
            self.vel.y = self.climb_vy;
            self.body_angle = 0.0;
            self.body_ang_vel = 0.0;
        }
    }

    /// Duração das ações temporais; `None` = contínua até troca externa.
    fn action_duration(action: Action) -> Option<f32> {
        match action {
            Action::Punch => Some(0.50),
            Action::Kick => Some(0.55),
            Action::Dodge => Some(0.45),
            Action::Wave => Some(1.20),
            Action::Crouch => Some(0.90),
            Action::PowerUp => Some(2.50),
            Action::Grab => Some(0.65),
            Action::Throw => Some(0.60),
            Action::Blast => Some(0.75),
            _ => None,
        }
    }

    /// Manda o personagem para outro plano de profundidade
    /// (0 fundo .. 1 frente); a troca é suave no step.
    pub fn set_depth_target(&mut self, depth: f32) {
        if depth.is_finite() {
            self.depth_target = depth.clamp(0.0, 1.0);
        }
    }
    /// Escala visual do plano: fundo 0,68x, histórico 1x, frente 1,32x.
    pub fn depth_scale(&self) -> f32 {
        0.68 + 0.64 * self.depth.clamp(0.0, 1.0)
    }
    /// Névoa atmosférica do plano (0 na frente/histórico).
    pub fn depth_fog(&self) -> f32 {
        (0.5 - self.depth.clamp(0.0, 1.0)).max(0.0) * 0.62
    }
    /// Deslocamento do chão do plano em px (fundo sobe, frente desce).
    pub fn depth_ground_offset(&self) -> f32 {
        (self.depth.clamp(0.0, 1.0) - 0.5) * 76.0
    }

    pub fn step_physics(&mut self, dt: f32) {
        // Saúde (item 12): KO conta para acordar com 30% de HP já
        // agachado; fora de combate há 3 s, regenera devagar
        // (PowerUp carrega a aura e cura rápido, Idle/Sit médio).
        self.time_since_damage += dt;
        if self.is_ko() {
            if self.grounded {
                self.ko_timer -= dt;
            }
            if self.ko_timer <= 0.0 && self.grounded {
                self.hp = self.max_hp * 0.30;
                self.bruises /= 2;
                self.scratches /= 2;
                self.time_since_damage = 3.0;
                self.sync_health_fields();
                self.set_action(Action::Crouch);
            }
        } else if self.hp < self.max_hp && self.time_since_damage > 3.0 {
            let rate = match self.action {
                Action::PowerUp => 14.0,
                Action::Idle | Action::Sit | Action::Crouch => 3.5,
                _ => 1.2,
            };
            self.hp = (self.hp + rate * dt).min(self.max_hp);
            self.sync_health_fields();
        }
        // Profundidade (K3): persegue o plano alvo a ~0,45/s.
        if dt.is_finite() && dt > 0.0 {
            let delta = self.depth_target - self.depth;
            let step = 0.45 * dt;
            self.depth += delta.clamp(-step, step);
        }
        let prev_action_time = self.action_time;
        self.action_time += dt;
        self.blend_time += dt;
        let was_grounded = self.grounded;

        // Fim da antecipação do pulo: só agora sai do chão, esticando.
        if self.action == Action::Jump
            && !self.jump_launched
            && self.grounded
            && self.action_time >= JUMP_ANTICIPATION
        {
            self.jump_launched = true;
            // Impulso muscular constante: em gravidade baixa o
            // mesmo pulo sobe muito mais e demora a voltar.
            // Carregando peso (P2) o mesmo impulso rende menos.
            self.vel.y = -700.0 / (1.0 + self.carry_mass.max(0.0) / 42.0)
                * (1.0 - 0.38 * self.water_submersion.clamp(0.0, 1.0))
                / (1.0 + (self.terrain_traction - 1.0).max(0.0) * 0.22);
            self.grounded = false;
            self.squash_spring.value = 1.24;
            self.squash_spring.velocity = 0.0;
        }

        // Impacto único por disparo: dispara ao cruzar o instante do golpe,
        // mesmo que o dt seja pequeno (janela repetida) ou grande (janela pulada).
        let impact_at = match self.action {
            Action::Punch => Some(0.19),
            Action::Kick => Some(0.20),
            _ => None,
        };
        if let Some(at) = impact_at {
            if !self.impact_fired && prev_action_time < at && self.action_time >= at {
                self.impact_fired = true;
                self.pending_impact = true;
            }
        }

        // Aura por segundo (não por chamada), com decaimento fora de PowerUp.
        if self.action == Action::PowerUp {
            self.aura_level = (self.aura_level + dt * 1.6).min(1.0);
        } else if self.action == Action::Shield {
            self.aura_level = (self.aura_level + dt * 0.9).min(0.85);
        } else {
            self.aura_level = (self.aura_level - dt * 0.8).max(0.0);
        }

        // Blink cycle
        self.blink_timer -= dt;
        if self.blink_timer <= 0.0 {
            self.blink_timer = 2.4 + ((self.pos.x.abs() * 0.013).sin().abs() * 2.1);
        }
        self.blink_amount = if self.blink_timer < 0.14 {
            1.0 - (self.blink_timer - 0.07).abs() / 0.07
        } else {
            0.0
        };

        // Vento empurrando o corpo (P2/P7): rajada forte acima do
        // limiar arrasta quem está parado no chão e acelera quem
        // está no ar sem controle (HitReact/KO); quem corre/pula
        // comanda o próprio corpo e só sente na capa/cabelo.
        let wind_excess = (self.scene_wind.x.abs() - 180.0).max(0.0);
        if wind_excess > 0.0 {
            let push = (wind_excess * 0.42).min(300.0) * self.scene_wind.x.signum();
            if self.grounded && matches!(self.action, Action::Idle | Action::Crouch | Action::Wave)
            {
                // Parado na rajada: desliza para uma velocidade
                // de arrasto (atrito do chão limita, não voa).
                let target = self.scene_wind.x.signum() * (wind_excess * 0.10).min(48.0);
                let k = 1.0 - (-4.0 * dt).exp();
                self.vel.x += (target - self.vel.x) * k;
            } else if !self.grounded && matches!(self.action, Action::HitReact | Action::KnockedOut)
            {
                self.vel.x += push * dt;
            }
        }
        // Escalada (P2): sem gravidade, velocidade vertical
        // perseguindo climb_vy com inércia leve, sem deslizar
        // de lado; teto de parede para não sair do mundo.
        if self.action == Action::Climb {
            let k = 1.0 - (-6.0 * dt).exp();
            self.vel.y += (self.climb_vy - self.vel.y) * k;
            self.vel.x *= (-8.0 * dt).exp();
            self.grounded = false;
        }
        // Ragdoll (P2): no ar girando, o ângulo integra com
        // leve arrasto angular; no chão assenta para zero.
        if !self.grounded && self.body_ang_vel != 0.0 {
            self.body_angle += self.body_ang_vel * dt;
            self.body_ang_vel *= (-0.25 * dt).exp();
        } else if self.grounded && self.body_angle != 0.0 {
            let k = 1.0 - (-10.0 * dt).exp();
            self.body_angle += (0.0 - self.body_angle) * k;
            if self.body_angle.abs() < 0.002 {
                self.body_angle = 0.0;
            }
            self.body_ang_vel = 0.0;
        }

        // Terreno (P7/P8): andando/correndo no chão, a velocidade
        // persegue a do roteiro × fator do terreno com taxa da
        // tração — gelo acelera/freia deslizando (taxa baixa),
        // lama e água cortam o alvo, rua seca chega na hora.
        // Só em terreno diferente da rua seca: no chão normal a
        // velocidade histórica manda (quique de colisão/parede
        // não é desfeito pelo controle).
        if self.grounded
            && matches!(self.action, Action::Walk | Action::Run)
            && self.desired_vx.is_finite()
            && ((self.terrain_traction - 1.0).abs() > 0.02
                || (self.terrain_speed_factor - 1.0).abs() > 0.02)
        {
            let target = self.desired_vx * self.terrain_speed_factor.clamp(0.05, 1.4);
            let rate = (9.0 * self.terrain_traction.clamp(0.05, 3.0)).clamp(0.7, 30.0);
            let k = 1.0 - (-rate * dt).exp();
            self.vel.x += (target - self.vel.x) * k;
        }
        // Água no corpo: arrasto forte e empuxo segurando a
        // queda — cair na água amortece, não afunda como pedra.
        if self.water_submersion > 0.02 {
            let sub = self.water_submersion.clamp(0.0, 1.0);
            let drag = (-3.2 * sub * dt).exp();
            self.vel.x *= drag;
            if !self.grounded {
                self.vel.y *= (-3.4 * sub * dt).exp();
                // Empuxo: empurra para a superfície devagar e a
                // água impõe velocidade terminal de afundamento
                // baixa — cair nela amortece, não atravessa.
                self.vel.y -= 780.0 * sub * dt;
                let max_sink = 320.0 - 190.0 * sub;
                if self.vel.y > max_sink {
                    self.vel.y = max_sink;
                }
            }
        }

        // Atrito do chão e arrasto do ar como decaimento exponencial:
        // o resultado não depende do dt (30 Hz e 240 Hz param igual).
        // Walk/Run mantêm a velocidade do roteiro (quem manda é o
        // evento); knockback (HitReact) e deslize pós-golpe decaem.
        // Deslocamento horizontal exato do decaimento exponencial
        // (integral de v0*e^-kt), não Euler: distância igual em
        // qualquer dt, não só a velocidade final.
        let drag_k = if self.grounded {
            // Tração do terreno manda no deslize: no gelo o
            // knockback atravessa a placa, na lama para na hora.
            let traction = self.terrain_traction.clamp(0.05, 3.0);
            match self.action {
                Action::Walk | Action::Run | Action::Jump => 0.0,
                Action::Dodge => 2.2 * traction,
                Action::HitReact => 5.5 * traction,
                Action::KnockedOut => 3.0 * traction,
                _ => 8.0 * traction,
            }
        } else if self.action == Action::Jump {
            0.12
        } else {
            0.35
        };
        let dx = if drag_k > 0.0 {
            let decay = (-drag_k * dt).exp();
            let dx = self.vel.x * (1.0 - decay) / drag_k;
            self.vel.x *= decay;
            if self.grounded
                && self.vel.x.abs() < 4.0 * self.terrain_traction.clamp(0.05, 1.0)
                && wind_excess == 0.0
            {
                self.vel.x = 0.0; // atrito estático: parou, parou (sem rajada)
            }
            dx
        } else {
            self.vel.x * dt
        };

        // Fase da passada avança pela distância que o corpo vai andar
        // neste step (sinal = sentido em relação ao facing; andar de
        // costas roda o ciclo ao contrário).
        if self.grounded && matches!(self.action, Action::Walk | Action::Run) {
            let (stride, ..) = gait_params(self.action, self.vel.x.abs(), self.config.height_scale);
            if stride > 1.0 {
                self.gait_phase += self.vel.x * self.facing * dt / stride;
            }
        }

        // Plataforma móvel (P8): quem está em cima é carregado
        // pela velocidade dela; sair da borda (ou ela quebrar)
        // tira o chão de baixo e o corpo cai.
        let effective_ground = self.ground_y.min(self.support_y);
        if self.grounded
            && self.support_y.is_finite()
            && (self.pos.y - self.support_y).abs() < 3.0
            && self.action != Action::Climb
        {
            self.pos.x += self.support_vel.x * dt;
            self.pos.y += self.support_vel.y * dt;
        }
        if self.grounded && self.action != Action::Climb && self.pos.y < effective_ground - 2.0 {
            self.grounded = false;
        }

        // Gravity & ground collision (assimétrica, com teto de queda)
        if !self.grounded && self.action != Action::Climb {
            let gs = self.gravity_scale.clamp(0.0, 2.0);
            let terminal = TERMINAL_VELOCITY * gs.max(0.12);
            self.vel.y = (self.vel.y + gravity_for(self.vel.y) * gs * dt).min(terminal);
        }
        self.pos.x += dx;
        self.pos.y += self.vel.y * dt;

        if self.action == Action::Climb {
            // Parede tem topo: não escala para fora do mundo.
            let top = self.ground_y - 560.0;
            if self.pos.y < top {
                self.pos.y = top;
                self.vel.y = self.vel.y.max(0.0);
            }
        }
        if self.pos.y >= effective_ground && !(self.action == Action::Climb && self.climb_vy < 0.0)
        {
            if !self.grounded && self.vel.y > 220.0 {
                // Squash de pouso proporcional à velocidade da queda; a
                // mola devolve com overshoot (follow-through).
                let depth = (self.vel.y / 3800.0).clamp(0.04, 0.28);
                self.squash_spring.value = 1.0 - depth;
                self.squash_spring.velocity = 0.0;
            }
            self.pos.y = effective_ground;
            self.vel.y = 0.0;
            self.grounded = true;
        }

        // Desceu escalando até o chão: solta a parede e fica de pé.
        if self.action == Action::Climb && self.grounded {
            self.set_action(Action::Idle);
        }
        // Auto-recover from HitReact once grounded after recoil completes
        if self.action == Action::HitReact && self.grounded && self.action_time > 0.75 {
            self.set_action(Action::Idle);
        }

        // Jump volta para Idle ao pousar.
        if self.action == Action::Jump && !was_grounded && self.grounded {
            self.set_action(Action::Idle);
        }

        // Ações temporais retornam para Idle ao fim da duração. O impacto
        // pendente é preservado para ainda disparar neste step (dt grande).
        if let Some(duration) = Self::action_duration(self.action) {
            if self.action_time >= duration {
                let pending = self.pending_impact;
                self.set_action(Action::Idle);
                self.pending_impact = pending;
            }
        }

        let _ = self.squash_spring.step(1.0, dt);
        self.update_pose(dt);

        // Secondary motion: cabelo e capa Verlet com colisão no corpo
        // (cabeça + tronco) e no chão. O vento soma o cenário (com
        // rajadas determinísticas) ao vento aparente do movimento.
        self.wind_time += dt;
        let gust =
            1.0 + 0.35 * (self.wind_time * 1.7).sin() + 0.20 * (self.wind_time * 4.3 + 1.3).sin();
        let wind = Vec2::new(
            self.scene_wind.x * gust - self.vel.x * 1.4 - self.facing * 45.0,
            self.scene_wind.y * gust - 25.0 * self.aura_level,
        );
        let hs = self.config.height_scale;
        let body = [
            (self.pose.head, 30.0 * hs),
            ((self.pose.shoulder + self.pose.hip) * 0.5, 34.0 * hs),
        ];
        self.hair_chain.update_with_colliders(
            self.pose.head + Vec2::new(-self.facing * 14.0 * hs, -14.0 * hs),
            wind,
            dt,
            Some(self.ground_y),
            &body,
        );
        if self.config.has_cape {
            self.cape_chain.update_with_colliders(
                self.pose.shoulder + Vec2::new(-self.facing * 12.0 * hs, 2.0),
                wind * 1.35,
                dt,
                Some(self.ground_y),
                &body,
            );
            // Malha de pano presa nos dois ombros (atrás do corpo):
            // largura acompanha a escala; vento um pouco mais forte
            // que o do corpo porque tecido pega rajada.
            let back = -self.facing;
            let anchor_a = self.pose.shoulder + Vec2::new(back * 26.0 * hs, -2.0);
            let anchor_b = self.pose.shoulder + Vec2::new(back * 2.0 * hs, 4.0);
            self.cape_cloth.update(
                anchor_a,
                anchor_b,
                wind * 0.85,
                dt,
                Some(self.ground_y),
                &body,
            );
        }
    }

    fn update_pose(&mut self, _dt: f32) {
        let s = self.config.height_scale;
        let f = self.facing;
        let t = self.action_time;

        let scale_y = self.squash_spring.value.clamp(0.7, 1.32);
        let scale_x = 1.0 / scale_y.sqrt();

        let leg_len1 = 44.0 * s;
        let leg_len2 = 44.0 * s;
        let arm_len1 = 36.0 * s;
        let arm_len2 = 34.0 * s;

        let mut hip_offset = Vec2::new(
            0.0,
            -86.0 * s * scale_y + self.terrain_sink.clamp(0.0, 60.0),
        );
        let mut torso_angle;
        let mut head_angle = 0.0_f32;

        let mut lf_target = self.pos + Vec2::new(-16.0 * f * s, 0.0);
        let mut rf_target = self.pos + Vec2::new(16.0 * f * s, 0.0);
        let mut lh_target;
        let mut rh_target;

        let mut smear_active = false;
        let mut smear_from = Vec2::ZERO;
        let mut smear_to = Vec2::ZERO;
        // Punch define o smear relativo ao ombro; Kick, em coordenadas absolutas.
        let mut smear_is_absolute = false;
        let impact_triggered = std::mem::take(&mut self.pending_impact);

        match self.action {
            Action::Idle => {
                let breath = (t * 2.4).sin();
                hip_offset.y += breath * 3.0 * s;
                torso_angle = breath * 0.03 * f;
                // Natural relaxed arms hanging nearly straight with gentle breathing sway
                lh_target = Vec2::new(-14.0 * f * s, 66.0 * s - breath * 2.0);
                rh_target = Vec2::new(18.0 * f * s, 64.0 * s - breath * 2.0);
            }
            Action::Walk | Action::Run => {
                // Ciclo amarrado à velocidade real: fase vem da distância
                // (gait_phase), amplitude/lean/bob crescem com a velocidade,
                // braços balançam opostos às pernas do mesmo lado.
                let speed = self.vel.x.abs();
                let (stride, lift, arm, lean, bob) = gait_params(self.action, speed, s);
                let phase = self.gait_phase;
                // Sentido do deslocamento em relação ao facing: o pé só
                // levanta na fase de balanço para a frente do movimento.
                let dir = if self.vel.x * f >= 0.0 { 1.0 } else { -1.0 };
                let lift_l = (phase.cos() * dir).max(0.0).powf(0.85) * lift;
                let lift_r = (-phase.cos() * dir).max(0.0).powf(0.85) * lift;
                hip_offset.y += -phase.sin().abs() * bob;
                torso_angle = (lean + (phase * 2.0).cos() * 0.02) * f;
                head_angle = -lean * 0.55 * f;
                lf_target = self.pos + Vec2::new(phase.sin() * stride * f, -lift_l);
                rf_target = self.pos + Vec2::new(-phase.sin() * stride * f, -lift_r);
                let run = self.action == Action::Run;
                let hand_y = if run { 22.0 * s } else { 46.0 * s };
                // Mão sobe um pouco quando balança para a frente.
                lh_target = Vec2::new(
                    -phase.sin() * arm * f + 8.0 * f * s,
                    hand_y - (-phase.sin()).max(0.0) * 8.0 * s,
                );
                rh_target = Vec2::new(
                    phase.sin() * arm * f + 8.0 * f * s,
                    hand_y - phase.sin().max(0.0) * 8.0 * s,
                );
            }
            Action::Jump => {
                if !self.jump_launched {
                    // Antecipação: agacha e joga os braços para trás antes
                    // de sair do chão (ease-in, carrega energia).
                    let p = ease_in_out(t / JUMP_ANTICIPATION);
                    hip_offset.y += 26.0 * s * p;
                    torso_angle = 0.30 * f * p;
                    head_angle = -0.16 * f * p;
                    lf_target = self.pos + Vec2::new(-24.0 * f * s, 0.0);
                    rf_target = self.pos + Vec2::new(24.0 * f * s, 0.0);
                    lh_target = Vec2::new(-30.0 * f * s, 38.0 * s)
                        .lerp(Vec2::new(-38.0 * f * s, 52.0 * s), p);
                    rh_target = Vec2::new(30.0 * f * s, 38.0 * s)
                        .lerp(Vec2::new(14.0 * f * s, 56.0 * s), p);
                } else {
                    torso_angle = 0.14 * f;
                    lf_target = self.pos + Vec2::new(-24.0 * f * s, -22.0 * s);
                    rf_target = self.pos + Vec2::new(26.0 * f * s, -12.0 * s);
                    lh_target = Vec2::new(-32.0 * f * s, -22.0 * s);
                    rh_target = Vec2::new(36.0 * f * s, -28.0 * s);
                }
            }
            Action::Punch => {
                // Antecipação (0..0.14) -> golpe eased (0.14..0.22) ->
                // segurar -> recuperação eased até a guarda (0.28..0.50).
                // Nenhum alvo salta entre fases: tudo interpola.
                let guard_r = Vec2::new(24.0 * f * s, 30.0 * s);
                let chamber_r = Vec2::new(-28.0 * f * s, 14.0 * s);
                let strike_r = Vec2::new(92.0 * f * s, 4.0 * s);
                let guard_l = Vec2::new(-20.0 * f * s, 34.0 * s);
                let chamber_l = Vec2::new(26.0 * f * s, 18.0 * s);
                let strike_l = Vec2::new(-34.0 * f * s, 22.0 * s);
                let stance;
                if t < 0.14 {
                    let p = ease_in_out(t / 0.14);
                    torso_angle = -0.22 * f * p;
                    hip_offset.y += 5.0 * s * p;
                    rh_target = guard_r.lerp(chamber_r, p);
                    lh_target = guard_l.lerp(chamber_l, p);
                    stance = p;
                } else if t < 0.28 {
                    let p = ease_out((t - 0.14) / 0.08);
                    torso_angle = lerp_f32(-0.22, 0.32, p) * f;
                    hip_offset.y += 5.0 * s * (1.0 - p);
                    rh_target = chamber_r.lerp(strike_r, p);
                    lh_target = chamber_l.lerp(strike_l, p);
                    smear_active = true;
                    smear_from = Vec2::new(10.0 * f * s, 10.0 * s);
                    smear_to = rh_target;
                    stance = 1.0;
                } else {
                    let p = ease_in_out((t - 0.28) / 0.22);
                    torso_angle = lerp_f32(0.32, 0.02, p) * f;
                    rh_target = strike_r.lerp(guard_r, p);
                    lh_target = strike_l.lerp(guard_l, p);
                    stance = 1.0 - p;
                }
                // Base abre na antecipação e fecha na recuperação.
                lf_target = self.pos + Vec2::new(lerp_f32(-16.0, -34.0, stance) * f * s, 0.0);
                rf_target = self.pos + Vec2::new(lerp_f32(16.0, 32.0, stance) * f * s, 0.0);
            }
            Action::Kick => {
                // Chute alto: recolher eased (0..0.14) -> extensão eased
                // (0.14..0.20) -> segurar -> recolher e plantar (0.30..0.55).
                let ground_r = self.pos + Vec2::new(16.0 * f * s, 0.0);
                let chamber_r = self.pos + Vec2::new(14.0 * f * s, -36.0 * s);
                let extend_r = self.pos + Vec2::new(92.0 * f * s, -94.0 * s);
                let guard_l = Vec2::new(-22.0 * f * s, 34.0 * s);
                let chamber_l = Vec2::new(-28.0 * f * s, 18.0 * s);
                let extend_l = Vec2::new(-38.0 * f * s, 12.0 * s);
                let guard_r = Vec2::new(22.0 * f * s, 34.0 * s);
                let chamber_arm_r = Vec2::new(26.0 * f * s, 20.0 * s);
                let extend_arm_r = Vec2::new(26.0 * f * s, 32.0 * s);
                if t < 0.14 {
                    let p = ease_in_out(t / 0.14);
                    torso_angle = -0.14 * f * p;
                    hip_offset.y += -4.0 * s * p;
                    rf_target = ground_r.lerp(chamber_r, p);
                    lh_target = guard_l.lerp(chamber_l, p);
                    rh_target = guard_r.lerp(chamber_arm_r, p);
                } else if t < 0.30 {
                    let p = ease_out((t - 0.14) / 0.06);
                    torso_angle = lerp_f32(-0.14, -0.38, p) * f;
                    head_angle = 0.22 * f * p;
                    hip_offset.y += -4.0 * s * (1.0 - p);
                    rf_target = chamber_r.lerp(extend_r, p);
                    smear_active = true;
                    smear_from = self.pos + Vec2::new(24.0 * f * s, -34.0 * s);
                    smear_to = rf_target;
                    smear_is_absolute = true;
                    lh_target = chamber_l.lerp(extend_l, p);
                    rh_target = chamber_arm_r.lerp(extend_arm_r, p);
                } else {
                    let p = ease_in_out((t - 0.30) / 0.25);
                    torso_angle = lerp_f32(-0.38, -0.02, p) * f;
                    head_angle = 0.22 * f * (1.0 - p);
                    rf_target = extend_r.lerp(self.pos + Vec2::new(24.0 * f * s, 0.0), p);
                    lh_target = extend_l.lerp(guard_l, p);
                    rh_target = extend_arm_r.lerp(guard_r, p);
                }
                lf_target = self.pos + Vec2::new(-16.0 * f * s, 0.0);
            }
            Action::Dodge => {
                // Envelope: entra rápido, segura, sai suave (sem teleporte
                // de tronco ao disparar nem ao voltar para Idle).
                let p = (t / 0.45).clamp(0.0, 1.0);
                let env = if p < 0.30 {
                    ease_out(p / 0.30)
                } else if p < 0.65 {
                    1.0
                } else {
                    1.0 - ease_in_out((p - 0.65) / 0.35)
                };
                torso_angle = -0.52 * f * env;
                head_angle = 0.18 * f * env;
                hip_offset.y += 18.0 * s * env;
                hip_offset.x += -14.0 * f * s * env;
                lf_target = self.pos + Vec2::new(lerp_f32(-16.0, -40.0, env) * f * s, 0.0);
                rf_target = self.pos + Vec2::new(lerp_f32(16.0, 28.0, env) * f * s, 0.0);
                lh_target = Vec2::new(-22.0 * f * s, 34.0 * s)
                    .lerp(Vec2::new(-30.0 * f * s, 22.0 * s), env);
                rh_target =
                    Vec2::new(22.0 * f * s, 34.0 * s).lerp(Vec2::new(24.0 * f * s, 30.0 * s), env);
            }
            Action::HitReact => {
                // Recuo proporcional ao dano acumulado: quem já
                // apanhou muito dobra mais a cada golpe novo.
                let hurt = 0.75 + self.damage * 0.9;
                let rec = (1.0 - (t / 0.75).clamp(0.0, 1.0)).powf(1.4) * hurt;
                let wobble = (t * 28.0).sin() * 4.0 * rec;
                torso_angle = -0.28 * f * rec;
                head_angle = -0.18 * f * rec;
                hip_offset.y += 12.0 * s * rec;
                hip_offset.x += -10.0 * f * rec + wobble;
                lf_target =
                    self.pos + Vec2::new(-28.0 * f * s * rec - 16.0 * f * s * (1.0 - rec), 0.0);
                rf_target = self.pos + Vec2::new(18.0 * f * s, 0.0);
                lh_target = Vec2::new(-26.0 * f * s, 18.0 * s + 22.0 * s * (1.0 - rec));
                rh_target = Vec2::new(22.0 * f * s, 18.0 * s + 18.0 * s * (1.0 - rec));
            }
            Action::PowerUp => {
                let pulse = (t * 16.0).sin();
                torso_angle = -0.06 * f;
                hip_offset.y += 6.0 * s + pulse * 2.5;
                lf_target = self.pos + Vec2::new(-30.0 * f * s, 0.0);
                rf_target = self.pos + Vec2::new(30.0 * f * s, 0.0);
                lh_target = Vec2::new(-44.0 * f * s, 32.0 * s);
                rh_target = Vec2::new(44.0 * f * s, 32.0 * s);
            }
            Action::Sit => {
                let breath = (t * 2.0).sin();
                hip_offset.y += 38.0 * s + breath * 1.5;
                torso_angle = -0.05 * f;
                lf_target = self.pos + Vec2::new(34.0 * f * s, -4.0 * s);
                rf_target = self.pos + Vec2::new(46.0 * f * s, -2.0 * s);
                lh_target = Vec2::new(14.0 * f * s, 42.0 * s);
                rh_target = Vec2::new(26.0 * f * s, 40.0 * s);
            }
            Action::Wave => {
                let wave = (t * 10.0).sin();
                torso_angle = 0.02 * f;
                lh_target = Vec2::new(-22.0 * f * s, 44.0 * s);
                rh_target = Vec2::new((34.0 + wave * 12.0) * f * s, -26.0 * s);
            }
            Action::Crouch => {
                let breath = (t * 3.0).sin();
                hip_offset.y += 32.0 * s + breath * 2.0;
                torso_angle = 0.28 * f;
                head_angle = -0.18 * f;
                lf_target = self.pos + Vec2::new(-28.0 * f * s, 0.0);
                rf_target = self.pos + Vec2::new(24.0 * f * s, 0.0);
                lh_target = Vec2::new(-18.0 * f * s, 32.0 * s);
                rh_target = Vec2::new(26.0 * f * s, 30.0 * s);
            }
            Action::Build => {
                // Ciclo de pedreiro (~0,85s): levanta o martelo,
                // bate assentando o tijolo, confere e repete. Tronco
                // inclinado para a parede, joelhos flexionados, mão
                // de trás segurando o próximo tijolo junto ao peito.
                let cycle = (t / 0.85).fract();
                let hammer = if cycle < 0.42 {
                    ease_in_out(cycle / 0.42) // levanta
                } else if cycle < 0.58 {
                    1.0 - ease_out((cycle - 0.42) / 0.16) // bate
                } else {
                    ((cycle - 0.58) / 0.42 * std::f32::consts::PI).sin() * 0.18 // confere
                };
                torso_angle = (0.30 + hammer * 0.10) * f;
                head_angle = -0.20 * f;
                hip_offset.y += 16.0 * s + hammer * 5.0 * s;
                hip_offset.x += 8.0 * f * s;
                lf_target = self.pos + Vec2::new(-30.0 * f * s, 0.0);
                rf_target = self.pos + Vec2::new(26.0 * f * s, 0.0);
                // Mão do martelo: sobe atrás da cabeça e desce na parede.
                rh_target = Vec2::new(
                    lerp_f32(58.0, 6.0, hammer) * f * s,
                    lerp_f32(34.0, -34.0, hammer) * s,
                );
                // Mão do tijolo: firme à frente, empurrando na batida.
                lh_target = Vec2::new((40.0 + (1.0 - hammer) * 8.0) * f * s, 40.0 * s);
            }
            Action::KnockedOut => {
                // Caído de costas: quadril no chão, tronco deitado
                // para trás, cabeça baixa, pernas esticadas para a
                // frente e braços abertos; respiração leve no peito.
                let breath = (t * 1.6).sin();
                hip_offset.y += 66.0 * s;
                hip_offset.x += -6.0 * f * s;
                torso_angle = (-1.32 + breath * 0.02) * f;
                head_angle = 0.30 * f;
                lf_target = self.pos + Vec2::new(38.0 * f * s, -2.0 * s);
                rf_target = self.pos + Vec2::new(66.0 * f * s, -6.0 * s);
                lh_target = Vec2::new(-52.0 * f * s, 52.0 * s);
                rh_target = Vec2::new(30.0 * f * s, 58.0 * s);
            }
            Action::Drive => {
                // Sentado ao volante: quadril baixo, tronco ereto
                // com balanço leve, as duas mãos no volante à
                // frente (girando um pouco), pés nos pedais.
                let sway = (t * 7.0).sin() * 1.6;
                let steer = (t * 0.9).sin() * 7.0;
                hip_offset.y += 40.0 * s + sway;
                hip_offset.x += -4.0 * f * s;
                torso_angle = -0.04 * f + sway * 0.004 * f;
                head_angle = 0.03 * f;
                lf_target = self.pos + Vec2::new(40.0 * f * s, -2.0 * s);
                rf_target = self.pos + Vec2::new(54.0 * f * s, -6.0 * s);
                lh_target = Vec2::new((46.0 + steer * 0.4) * f * s, 30.0 * s + steer);
                rh_target = Vec2::new((50.0 + steer * 0.4) * f * s, 16.0 * s - steer);
            }
            Action::Grab => {
                // Abaixa (0..0,30), estica as duas mãos para o
                // objeto no chão à frente e segura (0,30..0,65):
                // o evento physics Grab gruda o corpo nas mãos.
                let p = ease_in_out(t / 0.30);
                torso_angle = 0.52 * f * p;
                head_angle = -0.30 * f * p;
                hip_offset.y += 30.0 * s * p;
                hip_offset.x += 10.0 * f * s * p;
                lf_target = self.pos + Vec2::new(-26.0 * f * s, 0.0);
                rf_target = self.pos + Vec2::new(30.0 * f * s, 0.0);
                lh_target =
                    Vec2::new(-14.0 * f * s, 60.0 * s).lerp(Vec2::new(52.0 * f * s, 88.0 * s), p);
                rh_target =
                    Vec2::new(18.0 * f * s, 58.0 * s).lerp(Vec2::new(78.0 * f * s, 82.0 * s), p);
            }
            Action::Carry => {
                // Parado segurando: base aberta, respiração de
                // esforço; as mãos vão para o objeto no override
                // de carregamento abaixo.
                let strain = (t * 3.2).sin();
                torso_angle = 0.10 * f;
                head_angle = -0.05 * f;
                hip_offset.y += 6.0 * s + strain * 1.6 * s;
                lf_target = self.pos + Vec2::new(-26.0 * f * s, 0.0);
                rf_target = self.pos + Vec2::new(26.0 * f * s, 0.0);
                lh_target = Vec2::new(34.0 * f * s, 52.0 * s);
                rh_target = Vec2::new(62.0 * f * s, 48.0 * s);
            }
            Action::Throw => {
                // Arma para trás (0..0,22, tronco gira e agacha),
                // lança para frente/cima (0,22..0,34, smear) e
                // recupera o equilíbrio (0,34..0,60).
                let back_l = Vec2::new(-38.0 * f * s, 6.0 * s);
                let back_r = Vec2::new(-30.0 * f * s, -18.0 * s);
                let rel_l = Vec2::new(30.0 * f * s, 40.0 * s);
                let rel_r = Vec2::new(88.0 * f * s, -30.0 * s);
                let guard_l = Vec2::new(-18.0 * f * s, 48.0 * s);
                let guard_r = Vec2::new(26.0 * f * s, 44.0 * s);
                if t < 0.22 {
                    let p = ease_in_out(t / 0.22);
                    torso_angle = lerp_f32(0.10, -0.34, p) * f;
                    head_angle = 0.16 * f * p;
                    hip_offset.y += 14.0 * s * p;
                    lh_target = rel_l.lerp(back_l, p);
                    rh_target = guard_r.lerp(back_r, p);
                } else if t < 0.40 {
                    let p = ease_out((t - 0.22) / 0.12);
                    torso_angle = lerp_f32(-0.34, 0.38, p) * f;
                    head_angle = lerp_f32(0.16, -0.12, p) * f;
                    hip_offset.y += 14.0 * s * (1.0 - p) - 4.0 * s * p;
                    lh_target = back_l.lerp(rel_l, p);
                    rh_target = back_r.lerp(rel_r, p);
                    smear_active = true;
                    smear_from = back_r;
                    smear_to = rh_target;
                } else {
                    let p = ease_in_out((t - 0.40) / 0.20);
                    torso_angle = lerp_f32(0.38, 0.02, p) * f;
                    head_angle = -0.12 * f * (1.0 - p);
                    hip_offset.y += -4.0 * s * (1.0 - p);
                    lh_target = rel_l.lerp(guard_l, p);
                    rh_target = rel_r.lerp(guard_r, p);
                }
                lf_target = self.pos + Vec2::new(-30.0 * f * s, 0.0);
                rf_target = self.pos + Vec2::new(32.0 * f * s, 0.0);
            }
            Action::Blast => {
                // Carrega (0..0,30, mãos juntas recuando ao peito
                // com tronco girando), dispara (0,30..0,42, braços
                // esticados para a frente, tronco empurrando) e
                // segura o recuo até recuperar (0,42..0,75).
                let charge_l = Vec2::new(6.0 * f * s, 34.0 * s);
                let charge_r = Vec2::new(14.0 * f * s, 26.0 * s);
                let fire_l = Vec2::new(86.0 * f * s, 14.0 * s);
                let fire_r = Vec2::new(90.0 * f * s, 6.0 * s);
                let guard_l = Vec2::new(-18.0 * f * s, 44.0 * s);
                let guard_r = Vec2::new(24.0 * f * s, 40.0 * s);
                if t < 0.30 {
                    let p = ease_in_out(t / 0.30);
                    torso_angle = lerp_f32(0.02, -0.30, p) * f;
                    hip_offset.y += 12.0 * s * p;
                    hip_offset.x += -8.0 * f * s * p;
                    lh_target = guard_l.lerp(charge_l, p);
                    rh_target = guard_r.lerp(charge_r, p);
                } else if t < 0.48 {
                    let p = ease_out((t - 0.30) / 0.12);
                    torso_angle = lerp_f32(-0.30, 0.36, p) * f;
                    head_angle = -0.10 * f * p;
                    hip_offset.y += 12.0 * s * (1.0 - p);
                    hip_offset.x += lerp_f32(-8.0, 12.0, p) * f * s;
                    lh_target = charge_l.lerp(fire_l, p);
                    rh_target = charge_r.lerp(fire_r, p);
                    smear_active = true;
                    smear_from = charge_r;
                    smear_to = rh_target;
                } else {
                    let p = ease_in_out((t - 0.48) / 0.27);
                    torso_angle = lerp_f32(0.36, 0.02, p) * f;
                    hip_offset.x += 12.0 * f * s * (1.0 - p);
                    lh_target = fire_l.lerp(guard_l, p);
                    rh_target = fire_r.lerp(guard_r, p);
                }
                lf_target = self.pos + Vec2::new(-32.0 * f * s, 0.0);
                rf_target = self.pos + Vec2::new(30.0 * f * s, 0.0);
            }
            Action::Shield => {
                // Braços cruzados à frente do peito segurando a
                // bolha, base aberta e tronco levemente recuado;
                // tremulação do esforço de manter o escudo.
                let strain = (t * 9.0).sin() * 2.2;
                torso_angle = -0.14 * f;
                head_angle = 0.10 * f;
                hip_offset.y += 10.0 * s;
                hip_offset.x += -6.0 * f * s;
                lf_target = self.pos + Vec2::new(-34.0 * f * s, 0.0);
                rf_target = self.pos + Vec2::new(26.0 * f * s, 0.0);
                lh_target = Vec2::new(52.0 * f * s, 6.0 * s + strain);
                rh_target = Vec2::new(56.0 * f * s, 38.0 * s - strain);
            }
            Action::Climb => {
                // Escalando a parede à frente: corpo colado na
                // superfície, mãos alternando alcance alto/baixo
                // agarrando, pés alternando apoio com joelho
                // dobrado; fase pela distância vertical escalada
                // (parado na parede = pose congelada agarrando).
                let phase = self.pos.y * 0.055;
                let reach_l = (phase.sin() * 0.5 + 0.5).powf(0.8);
                let reach_r = ((-phase).sin() * 0.5 + 0.5).powf(0.8);
                torso_angle = 0.16 * f;
                head_angle = -0.34 * f;
                hip_offset.x += 14.0 * f * s;
                hip_offset.y += (phase * 2.0).sin().abs() * -4.0 * s;
                lh_target = Vec2::new(
                    (34.0 + reach_l * 14.0) * f * s,
                    lerp_f32(6.0, -52.0, reach_l) * s,
                );
                rh_target = Vec2::new(
                    (34.0 + reach_r * 14.0) * f * s,
                    lerp_f32(6.0, -52.0, reach_r) * s,
                );
                lf_target = self.pos + Vec2::new(30.0 * f * s, lerp_f32(-4.0, -46.0, reach_r) * s);
                rf_target = self.pos + Vec2::new(30.0 * f * s, lerp_f32(-4.0, -46.0, reach_l) * s);
            }
        }

        // Carregando objeto (P2): nas posturas de locomoção as
        // duas mãos seguram os cantos de baixo do corpo físico
        // (mesma âncora do render) e o peso inclina o tronco e
        // abaixa o quadril — barril dobra mais que bola.
        let carrying_pose = self.carry_mass > 0.0
            && matches!(
                self.action,
                Action::Idle
                    | Action::Walk
                    | Action::Run
                    | Action::Crouch
                    | Action::Carry
                    | Action::Jump
            );
        if carrying_pose {
            let load = (self.carry_mass / 22.0).clamp(0.15, 1.15);
            torso_angle += 0.16 * load * f;
            hip_offset.y += 11.0 * load * s;
            hip_offset.x += 5.0 * load * f * s;
        }

        let hip = self.pos + hip_offset;
        let torso_vec = Vec2::new(0.0, -66.0 * s * scale_y).rotate(torso_angle);
        let shoulder = hip + torso_vec;
        let head = shoulder + Vec2::new(0.0, -34.0 * s).rotate(torso_angle + head_angle);

        // Anatomical IK bend directions (Y-down screen coords):
        // knees bend FORWARD (-f), elbows bend BACKWARD (+f)
        let (left_knee, left_foot) = solve_ik_2bone(hip, lf_target, leg_len1, leg_len2, -f);
        let (right_knee, right_foot) = solve_ik_2bone(hip, rf_target, leg_len1, leg_len2, -f);

        if carrying_pose {
            // Mãos nos cantos inferiores do objeto carregado:
            // esquerda embaixo (sustenta), direita na frente
            // (segura). Alvos absolutos -> relativos ao ombro.
            let half = self.carry_half * s;
            let anchor = carry_anchor(self.pos, f, half, s);
            let left_abs = anchor + Vec2::new(-f * half.x * 0.45, half.y * 0.92);
            let right_abs = anchor + Vec2::new(f * half.x * 0.88, half.y * 0.55);
            lh_target = left_abs - shoulder;
            rh_target = right_abs - shoulder;
        }
        let (left_elbow, left_hand) =
            solve_ik_2bone(shoulder, shoulder + lh_target, arm_len1, arm_len2, f);
        let (right_elbow, right_hand) =
            solve_ik_2bone(shoulder, shoulder + rh_target, arm_len1, arm_len2, f);

        let target = Pose {
            hip,
            shoulder,
            head,
            torso_angle,
            head_angle,
            left_elbow,
            left_hand,
            right_elbow,
            right_hand,
            left_knee,
            left_foot,
            right_knee,
            right_foot,
            scale_x,
            scale_y,
            blink: self.blink_amount,
            viseme: self.viseme,
            smear_active,
            smear_from: if smear_is_absolute {
                smear_from
            } else {
                shoulder + smear_from
            },
            smear_to: if smear_is_absolute {
                smear_to
            } else {
                shoulder + smear_to
            },
            impact_triggered,
            aura_intensity: self.aura_level,
        };
        // Vento inclinando o tronco (P2/P7): rajada forte dobra
        // o corpo a favor do vento mesmo sem arrastar os pés.
        let wind_lean = (self.scene_wind.x / 2400.0).clamp(-0.26, 0.26);
        let mut target = target;
        if wind_lean.abs() > 0.01 && self.action != Action::Climb {
            let pivot = target.hip;
            for v in [
                &mut target.shoulder,
                &mut target.head,
                &mut target.left_elbow,
                &mut target.left_hand,
                &mut target.right_elbow,
                &mut target.right_hand,
            ] {
                *v = pivot + (*v - pivot).rotate(wind_lean);
            }
            target.torso_angle += wind_lean;
            target.head_angle -= wind_lean * 0.6;
        }
        // Ragdoll (P2): corpo inteiro girando em volta do quadril
        // com membros soltos balançando pela rotação — lançado
        // de verdade, não pose dura deslizando no ar.
        if self.body_angle.abs() > 0.01 && !self.grounded {
            let pivot = target.hip;
            let flail = (self.body_angle * 2.0).sin() * 16.0 * s;
            target.left_hand += Vec2::new(-flail, flail * 0.6);
            target.right_hand += Vec2::new(flail, -flail * 0.6);
            target.left_foot += Vec2::new(flail * 0.8, flail * 0.4);
            target.right_foot += Vec2::new(-flail * 0.8, -flail * 0.4);
            for v in [
                &mut target.shoulder,
                &mut target.head,
                &mut target.left_elbow,
                &mut target.left_hand,
                &mut target.right_elbow,
                &mut target.right_hand,
                &mut target.left_knee,
                &mut target.left_foot,
                &mut target.right_knee,
                &mut target.right_foot,
            ] {
                *v = pivot + (*v - pivot).rotate(self.body_angle);
            }
            target.torso_angle += self.body_angle;
        }
        // Blend de transição entre ações (smoothstep), com a pose anterior
        // reancorada na posição atual do ator.
        self.pose = match &self.blend_from {
            Some(from) if self.blend_duration > 0.0 && self.blend_time < self.blend_duration => {
                let alpha = ease_in_out(self.blend_time / self.blend_duration);
                let anchored = from.translated(self.pos - self.blend_from_pos);
                anchored.lerp(&target, alpha)
            }
            _ => target,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_jump_and_land_physics() {
        let mut c = CharacterState::new(
            CharacterConfig::shonen_hero("hero", "Kaito"),
            Vec2::new(200.0, 500.0),
            1.0,
            500.0,
        );
        c.set_action(Action::Jump);
        for _ in 0..120 {
            c.step_physics(1.0 / 120.0);
        }
        assert!(c.grounded, "Character should land back on ground");
        assert!((c.pos.y - 500.0).abs() < 0.01);
    }

    #[test]
    fn test_punch_triggers_impact() {
        let mut c = CharacterState::new(
            CharacterConfig::shonen_rival("rival", "Ren"),
            Vec2::new(400.0, 500.0),
            -1.0,
            500.0,
        );
        c.set_action(Action::Punch);
        let mut saw_impact = false;
        for _ in 0..40 {
            c.step_physics(1.0 / 120.0);
            if c.pose.impact_triggered {
                saw_impact = true;
            }
        }
        assert!(saw_impact);
    }
    fn hero() -> CharacterState {
        CharacterState::new(
            CharacterConfig::shonen_hero("hero", "Kaito"),
            Vec2::new(400.0, 500.0),
            1.0,
            500.0,
        )
    }

    #[test]
    fn test_kick_smear_stays_on_foot() {
        let mut c = hero();
        c.set_action(Action::Kick);
        c.step_physics(0.20);
        assert!(c.pose.smear_active);
        let dist = c.pose.smear_to.distance(c.pose.right_foot);
        assert!(
            dist < 12.0,
            "smear_to deveria ficar sobre o pe, dist={dist}"
        );
        assert!((c.pose.smear_to.x - 492.0).abs() < 1.0);
    }

    #[test]
    fn test_impact_fires_exactly_once_small_and_large_dt() {
        for action in [Action::Punch, Action::Kick] {
            let mut c = hero();
            c.set_action(action);
            let mut count = 0;
            for _ in 0..240 {
                c.step_physics(1.0 / 120.0);
                if c.pose.impact_triggered {
                    count += 1;
                }
            }
            assert_eq!(count, 1, "{action:?} a 120Hz deveria disparar 1 impacto");

            let mut c = hero();
            c.set_action(action);
            c.step_physics(0.60);
            assert!(
                c.pose.impact_triggered,
                "{action:?} com dt grande nao pode pular o impacto"
            );
            c.step_physics(0.60);
            assert!(
                !c.pose.impact_triggered,
                "{action:?} nao pode repetir o impacto"
            );
        }
    }

    #[test]
    fn test_aura_charges_per_second_not_per_call() {
        let mut slow = hero();
        slow.set_action(Action::PowerUp);
        for _ in 0..15 {
            slow.step_physics(1.0 / 30.0);
        }
        let mut fast = hero();
        fast.set_action(Action::PowerUp);
        for _ in 0..60 {
            fast.step_physics(1.0 / 120.0);
        }
        assert!(
            (slow.aura_level - fast.aura_level).abs() < 0.02,
            "aura 30Hz={} vs 120Hz={}",
            slow.aura_level,
            fast.aura_level
        );
        assert!(slow.aura_level > 0.5);
        // Decai fora de PowerUp.
        slow.set_action(Action::Idle);
        let before = slow.aura_level;
        for _ in 0..30 {
            slow.step_physics(1.0 / 30.0);
        }
        assert!(slow.aura_level < before);
    }

    #[test]
    fn test_timed_actions_return_to_idle_and_retrigger() {
        for action in [
            Action::Punch,
            Action::Kick,
            Action::Dodge,
            Action::Wave,
            Action::Crouch,
            Action::PowerUp,
        ] {
            let mut c = hero();
            c.set_action(action);
            for _ in 0..360 {
                c.step_physics(1.0 / 120.0);
            }
            assert_eq!(
                c.action,
                Action::Idle,
                "{action:?} deveria voltar para Idle"
            );
        }

        // Jump volta para Idle ao pousar.
        let mut c = hero();
        c.set_action(Action::Jump);
        for _ in 0..240 {
            c.step_physics(1.0 / 120.0);
        }
        assert!(c.grounded);
        assert_eq!(c.action, Action::Idle);

        // Redisparo da mesma acao reinicia relogio e impacto.
        let mut c = hero();
        c.set_action(Action::Punch);
        let mut count = 0;
        for _ in 0..60 {
            c.step_physics(1.0 / 120.0);
            if c.pose.impact_triggered {
                count += 1;
            }
        }
        assert_eq!(count, 1);
        c.set_action(Action::Punch);
        assert_eq!(c.action_time, 0.0);
        for _ in 0..60 {
            c.step_physics(1.0 / 120.0);
            if c.pose.impact_triggered {
                count += 1;
            }
        }
        assert_eq!(count, 2, "segundo Punch deveria disparar novo impacto");
    }

    #[test]
    fn test_pose_blend_no_limb_teleport_on_action_change() {
        let mut c = hero();
        for _ in 0..30 {
            c.step_physics(1.0 / 120.0);
        }
        let hand_before = c.pose.right_hand;
        let hip_before = c.pose.hip;
        c.set_action(Action::Crouch);
        c.step_physics(1.0 / 120.0);
        // Sem blend, mão/quadril saltariam dezenas de px num único step.
        assert!(
            c.pose.right_hand.distance(hand_before) < 6.0,
            "mao teleportou no blend: {}",
            c.pose.right_hand.distance(hand_before)
        );
        assert!(c.pose.hip.distance(hip_before) < 6.0);
        // Blend termina e a pose de agachamento chega de verdade.
        for _ in 0..60 {
            c.step_physics(1.0 / 120.0);
        }
        assert!(
            c.pose.hip.y > hip_before.y + 18.0,
            "agachamento nao chegou: hip {} -> {}",
            hip_before.y,
            c.pose.hip.y
        );
    }

    #[test]
    fn test_punch_and_kick_limbs_move_continuously() {
        for action in [Action::Punch, Action::Kick, Action::Dodge] {
            let mut c = hero();
            for _ in 0..30 {
                c.step_physics(1.0 / 120.0);
            }
            c.set_action(action);
            let mut prev_hand = c.pose.right_hand;
            let mut prev_foot = c.pose.right_foot;
            let mut max_hand = 0.0_f32;
            let mut max_foot = 0.0_f32;
            for _ in 0..240 {
                c.step_physics(1.0 / 240.0);
                max_hand = max_hand.max(c.pose.right_hand.distance(prev_hand));
                max_foot = max_foot.max(c.pose.right_foot.distance(prev_foot));
                prev_hand = c.pose.right_hand;
                prev_foot = c.pose.right_foot;
            }
            // Golpe eased é rápido de propósito (~20px/step a 240Hz na
            // extensão); teleporte de fase seria o alvo inteiro de uma vez
            // (60-120px). O limiar separa os dois.
            assert!(
                max_hand < 28.0,
                "{action:?}: mao saltou {max_hand}px num step de 1/240"
            );
            assert!(
                max_foot < 28.0,
                "{action:?}: pe saltou {max_foot}px num step de 1/240"
            );
        }
    }

    #[test]
    fn test_jump_anticipation_crouches_before_leaving_ground() {
        let mut c = hero();
        for _ in 0..30 {
            c.step_physics(1.0 / 120.0);
        }
        let hip_idle = c.pose.hip.y;
        c.set_action(Action::Jump);
        for _ in 0..6 {
            c.step_physics(1.0 / 120.0); // 0.05s: ainda antecipando
        }
        assert!(c.grounded, "pulo saiu do chao sem antecipacao");
        assert!(
            c.pose.hip.y > hip_idle + 4.0,
            "sem agachamento de antecipacao: {} -> {}",
            hip_idle,
            c.pose.hip.y
        );
        for _ in 0..18 {
            c.step_physics(1.0 / 120.0); // total 0.20s: ja voando
        }
        assert!(!c.grounded, "pulo nao saiu do chao apos antecipacao");
        assert!(c.vel.y < 0.0, "subindo apos o lancamento");
    }

    #[test]
    fn test_landing_squash_overshoots() {
        let mut c = hero();
        c.set_action(Action::Jump);
        let mut landed_at = None;
        let mut min_scale = 1.0_f32;
        let mut max_scale_after = 1.0_f32;
        for i in 0..360 {
            let was_air = !c.grounded;
            c.step_physics(1.0 / 120.0);
            if was_air && c.grounded && landed_at.is_none() {
                landed_at = Some(i);
            }
            if landed_at.is_some() {
                min_scale = min_scale.min(c.pose.scale_y);
                max_scale_after = max_scale_after.max(c.pose.scale_y);
            }
        }
        assert!(landed_at.is_some(), "nunca pousou");
        assert!(min_scale < 0.88, "sem squash de pouso: min={min_scale}");
        assert!(
            max_scale_after > 1.03,
            "sem overshoot apos pouso: max={max_scale_after}"
        );
    }

    #[test]
    fn test_gait_phase_follows_distance_not_clock() {
        // Parado em Walk: fase congelada (nada de andar no lugar).
        let mut still = hero();
        still.set_action(Action::Walk);
        still.vel.x = 0.0;
        for _ in 0..120 {
            still.step_physics(1.0 / 120.0);
        }
        assert_eq!(still.gait_phase, 0.0);

        // Andando: fase avança com a distância; mais rápido = fase mais
        // rápida, mas a passada também alonga (não é só acelerar o relógio).
        let phase_after = |vx: f32| {
            let mut c = hero();
            c.set_action(Action::Walk);
            c.vel.x = vx;
            for _ in 0..120 {
                c.step_physics(1.0 / 120.0);
            }
            c.gait_phase
        };
        let slow = phase_after(105.0);
        let fast = phase_after(210.0);
        assert!(slow > 1.5, "fase lenta demais: {slow}");
        assert!(
            fast > slow * 1.2,
            "rapido nao avancou mais: {slow} -> {fast}"
        );
        assert!(fast < slow * 2.0, "passada nao alongou: {slow} -> {fast}");

        // De costas: o ciclo roda ao contrário.
        assert!(phase_after(-105.0) < 0.0);
    }

    #[test]
    fn test_gait_arms_swing_opposite_to_legs_and_lean_scales() {
        let mut c = hero();
        c.set_action(Action::Run);
        c.vel.x = 380.0;
        let mut checked = 0;
        let mut hip_min = f32::MAX;
        let mut hip_max = f32::MIN;
        for i in 0..240 {
            c.step_physics(1.0 / 120.0);
            if i < 30 {
                continue; // blend inicial
            }
            hip_min = hip_min.min(c.pose.hip.y);
            hip_max = hip_max.max(c.pose.hip.y);
            let left_foot = c.pose.left_foot.x - c.pos.x;
            if left_foot > 25.0 {
                // Pé esquerdo à frente => mão esquerda atrás da direita.
                assert!(
                    c.pose.left_hand.x < c.pose.right_hand.x,
                    "braco nao opos a perna: pe={left_foot} maos {} x {}",
                    c.pose.left_hand.x,
                    c.pose.right_hand.x
                );
                checked += 1;
            }
        }
        assert!(checked > 5, "amostras insuficientes: {checked}");
        assert!(
            hip_max - hip_min > 8.0,
            "sem bob de corrida: {}",
            hip_max - hip_min
        );
        assert!(
            c.pose.torso_angle > 0.25,
            "corrida sem inclinacao: {}",
            c.pose.torso_angle
        );

        // Caminhada lenta inclina bem menos que corrida.
        let mut w = hero();
        w.set_action(Action::Walk);
        w.vel.x = 80.0;
        for _ in 0..120 {
            w.step_physics(1.0 / 120.0);
        }
        assert!(
            w.pose.torso_angle.abs() < 0.15,
            "walk inclinou demais: {}",
            w.pose.torso_angle
        );
    }

    #[test]
    fn test_ground_friction_dt_independent_and_knockback_decays() {
        let run = |hz: f32| {
            let mut c = hero();
            c.set_action(Action::HitReact);
            c.vel.x = 500.0;
            let steps = (hz * 0.5) as usize;
            for _ in 0..steps {
                c.step_physics(1.0 / hz);
            }
            (c.vel.x, c.pos.x)
        };
        let (v30, x30) = run(30.0);
        let (v240, x240) = run(240.0);
        assert!(
            (v30 - v240).abs() < 3.0,
            "atrito depende do dt: {v30} vs {v240}"
        );
        assert!(
            (x30 - x240).abs() < 6.0,
            "distancia depende do dt: {x30} vs {x240}"
        );
        assert!(v30 > 0.0 && v30 < 80.0, "knockback nao decaiu: {v30}");

        // Atrito estático: deslize pequeno para de vez (zero exato).
        let mut c = hero();
        c.vel.x = 30.0;
        for _ in 0..240 {
            c.step_physics(1.0 / 120.0);
        }
        assert_eq!(c.vel.x, 0.0);
    }

    #[test]
    fn test_asymmetric_gravity_rise_slower_than_fall() {
        assert!(gravity_for(-500.0) < GRAVITY);
        assert!(gravity_for(500.0) > GRAVITY);
        assert!(
            gravity_for(0.0) < gravity_for(-500.0),
            "sem suspensao no apice"
        );

        let mut c = hero();
        for _ in 0..30 {
            c.step_physics(1.0 / 120.0);
        }
        c.set_action(Action::Jump);
        let mut rise_steps = 0;
        let mut fall_steps = 0;
        let mut min_y = c.pos.y;
        let mut launched = false;
        for _ in 0..360 {
            c.step_physics(1.0 / 120.0);
            min_y = min_y.min(c.pos.y);
            if !c.grounded {
                launched = true;
                if c.vel.y < 0.0 {
                    rise_steps += 1;
                } else {
                    fall_steps += 1;
                }
            } else if launched {
                break;
            }
        }
        assert!(launched && c.grounded, "pulo nao completou");
        assert!(
            rise_steps > fall_steps + 4,
            "subida ({rise_steps}) nao e mais lenta que descida ({fall_steps})"
        );
        let height = 500.0 - min_y;
        assert!(
            (130.0..=185.0).contains(&height),
            "altura do pulo mudou demais: {height}"
        );
    }

    #[test]
    fn test_terminal_velocity_and_squash_proportional_to_drop() {
        // Queda longa respeita o teto.
        let mut c = hero();
        c.pos.y = -100_000.0;
        c.ground_y = 500.0;
        c.grounded = false;
        for _ in 0..600 {
            c.step_physics(1.0 / 120.0);
            assert!(
                c.vel.y <= TERMINAL_VELOCITY + 0.01,
                "passou do teto: {}",
                c.vel.y
            );
        }
        assert!(c.vel.y > TERMINAL_VELOCITY - 1.0, "nunca chegou ao teto");

        // Queda maior => squash de pouso mais fundo.
        let min_scale_after_drop = |drop: f32| {
            let mut c = hero();
            c.pos.y = 500.0 - drop;
            c.grounded = false;
            let mut min_scale = 1.0_f32;
            for _ in 0..360 {
                c.step_physics(1.0 / 120.0);
                if c.grounded {
                    min_scale = min_scale.min(c.pose.scale_y);
                }
            }
            min_scale
        };
        let shallow = min_scale_after_drop(90.0);
        let deep = min_scale_after_drop(420.0);
        assert!(
            deep < shallow - 0.04,
            "squash nao proporcional: {shallow} vs {deep}"
        );
    }

    #[test]
    fn test_gravidade_baixa_flutua_e_pulo_sobe_mais() {
        // Na rua: pulo pousa em ~1s. Com gravidade lunar (0,16):
        // o mesmo impulso fica muito mais tempo no ar e sobe mais.
        let mut rua = hero();
        rua.set_action(Action::Jump);
        let mut min_rua = rua.pos.y;
        for _ in 0..240 {
            rua.step_physics(1.0 / 120.0);
            min_rua = min_rua.min(rua.pos.y);
        }
        assert!(rua.grounded, "na rua devia ter pousado");
        let mut lua = hero();
        lua.gravity_scale = 0.16;
        lua.set_action(Action::Jump);
        let mut min_lua = lua.pos.y;
        for _ in 0..240 {
            lua.step_physics(1.0 / 120.0);
            min_lua = min_lua.min(lua.pos.y);
        }
        assert!(!lua.grounded, "na Lua ainda devia estar no ar após 2s");
        assert!(
            min_lua < min_rua - 40.0,
            "pulo lunar devia subir mais: {min_lua} vs {min_rua}"
        );
        // Gravidade zero: impulso não decai (flutua em linha reta).
        let mut espaco = hero();
        espaco.gravity_scale = 0.0;
        espaco.grounded = false;
        espaco.vel = Vec2::new(60.0, -120.0);
        for _ in 0..120 {
            espaco.step_physics(1.0 / 120.0);
        }
        assert!(
            (espaco.vel.y + 120.0).abs() < 0.01,
            "sem gravidade a velocidade muda: {}",
            espaco.vel.y
        );
    }

    #[test]
    fn test_dano_proporcional_hematoma_e_membro_machucado() {
        let mut c = hero();
        let r = c.apply_damage(12.0, Vec2::new(310.0, -210.0));
        assert_eq!(r.applied, 12.0);
        assert_eq!(c.hp, 88.0);
        assert!((c.damage - 0.12).abs() < 1e-6);
        assert_eq!(c.bruises, 1);
        assert_eq!(c.action, Action::HitReact);
        assert!(
            (c.vel.x - 310.0).abs() < 1.0,
            "empurrão do soco: {}",
            c.vel.x
        );
        // Chute (22) lança bem mais que soco e arranha.
        let mut d = hero();
        d.apply_damage(22.0, Vec2::new(310.0, -250.0));
        assert!(
            d.vel.x > c.vel.x * 1.6,
            "chute não lançou mais: {} x {}",
            d.vel.x,
            c.vel.x
        );
        assert_eq!(d.scratches, 1);
        // Vida baixa machuca membros por limiar; curar restaura.
        c.apply_damage(60.0, Vec2::ZERO);
        assert!(!c.right_arm_intact && !c.left_arm_intact && !c.right_leg_intact);
        assert!(c.left_leg_intact, "perna esquerda só machuca abaixo de 20%");
        assert_eq!(c.heal(80.0), 72.0);
        assert_eq!(c.hp, 100.0);
        assert!(c.right_arm_intact && c.left_leg_intact);
        // Inválidos ignorados.
        assert!(!c.apply_damage(f32::NAN, Vec2::ZERO).any());
        assert!(!c.apply_damage(-5.0, Vec2::ZERO).any());
        assert_eq!(c.hp, 100.0);
    }

    #[test]
    fn test_ko_caido_trava_acao_e_acorda_recuperando() {
        let mut c = hero();
        let r = c.apply_damage(150.0, Vec2::new(310.0, -250.0));
        assert!(r.knocked_out_now && c.is_ko());
        assert_eq!(c.action, Action::KnockedOut);
        // Caído não apanha mais nem levanta por ação do roteiro.
        assert!(!c.apply_damage(10.0, Vec2::ZERO).any());
        c.set_action(Action::Wave);
        assert_eq!(c.action, Action::KnockedOut);
        assert_eq!(c.heal(50.0), 0.0, "cura comum não acorda KO");
        // Pousa e fica caído (pose baixa) até acordar com 30%.
        for _ in 0..120 {
            c.step_physics(1.0 / 120.0);
        }
        assert!(c.is_ko() && c.grounded);
        assert!(
            c.pose.hip.y > c.pos.y - 40.0,
            "KO devia estar deitado: hip={:?}",
            c.pose.hip
        );
        for _ in 0..(120 * 5) {
            c.step_physics(1.0 / 120.0);
        }
        assert!(!c.is_ko(), "não acordou sozinho");
        assert!(c.hp >= 30.0, "acordou com HP {} (esperado >=30)", c.hp);
        // Revive levanta na hora com o HP pedido.
        c.apply_damage(200.0, Vec2::ZERO);
        assert!(c.is_ko());
        assert!(c.revive(65.0));
        assert_eq!(c.hp, 65.0);
        assert_eq!(c.action, Action::Crouch);
    }

    #[test]
    fn test_regeneracao_so_fora_de_combate_e_powerup_cura_rapido() {
        let mut c = hero();
        c.apply_damage(40.0, Vec2::ZERO);
        c.set_action(Action::Idle);
        // 2 s apanhando recente: nada de regenerar.
        for _ in 0..240 {
            c.step_physics(1.0 / 120.0);
        }
        assert_eq!(c.hp, 60.0);
        // Depois de 3 s sem dano, Idle regenera devagar.
        for _ in 0..(120 * 4) {
            c.step_physics(1.0 / 120.0);
        }
        assert!(c.hp > 66.0 && c.hp < 80.0, "regen Idle: {}", c.hp);
        // PowerUp cura muito mais rápido no mesmo tempo.
        let mut d = hero();
        d.apply_damage(40.0, Vec2::ZERO);
        d.time_since_damage = 10.0;
        d.set_action(Action::PowerUp);
        for _ in 0..(120 * 2) {
            d.step_physics(1.0 / 120.0);
        }
        assert!(d.hp > 85.0, "PowerUp devia curar rápido: {}", d.hp);
    }

    #[test]
    fn carregar_pesa_na_pose_e_maos_seguram_o_objeto() {
        let mut livre = hero();
        livre.set_action(Action::Idle);
        for _ in 0..60 {
            livre.step_physics(1.0 / 120.0);
        }
        let mut pesado = hero();
        pesado.carry_mass = 22.0; // barril
        pesado.carry_half = Vec2::new(27.0, 40.0);
        pesado.set_action(Action::Carry);
        for _ in 0..60 {
            pesado.step_physics(1.0 / 120.0);
        }
        // Peso abaixa o quadril e inclina o tronco p/ frente.
        assert!(
            pesado.pose.hip.y > livre.pose.hip.y + 4.0,
            "quadril {} x livre {}",
            pesado.pose.hip.y,
            livre.pose.hip.y
        );
        assert!(
            pesado.pose.torso_angle > livre.pose.torso_angle + 0.08,
            "tronco {} x livre {}",
            pesado.pose.torso_angle,
            livre.pose.torso_angle
        );
        // Mãos à frente, junto aos cantos de baixo do objeto.
        let anchor = carry_anchor(pesado.pos, pesado.facing, pesado.carry_half, 1.0);
        assert!(
            pesado.pose.right_hand.x > pesado.pos.x + 34.0,
            "mão da frente em {}",
            pesado.pose.right_hand.x
        );
        assert!(
            (pesado.pose.left_hand.y - (anchor.y + 40.0)).abs() < 34.0,
            "mão de baixo {} x fundo do objeto {}",
            pesado.pose.left_hand.y,
            anchor.y + 40.0
        );
        // Pulo carregando rende menos que livre.
        let apex = |mass: f32| {
            let mut c = hero();
            c.carry_mass = mass;
            c.set_action(Action::Jump);
            let mut top = c.pos.y;
            for _ in 0..240 {
                c.step_physics(1.0 / 120.0);
                top = top.min(c.pos.y);
            }
            c.ground_y - top
        };
        assert!(
            apex(22.0) < apex(0.0) * 0.75,
            "pulo pesado {} livre {}",
            apex(22.0),
            apex(0.0)
        );
    }

    #[test]
    fn grab_abaixa_e_throw_arma_e_lanca() {
        let mut c = hero();
        c.set_action(Action::Grab);
        for _ in 0..72 {
            c.step_physics(1.0 / 120.0);
        } // 0,6 s
        assert!(
            c.pose.hip.y > c.pos.y - 70.0,
            "agachou p/ pegar: {}",
            c.pose.hip.y
        );
        assert!(
            c.pose.right_hand.x > c.pos.x + 40.0,
            "mão esticada p/ frente"
        );
        assert!(c.pose.right_hand.y > c.pos.y - 80.0, "mão baixa, no objeto");
        // Throw: mão arma atrás e depois lança p/ frente/cima.
        let mut d = hero();
        d.set_action(Action::Throw);
        for _ in 0..20 {
            d.step_physics(1.0 / 120.0);
        } // ~0,17 s armado
        let armed = d.pose.right_hand;
        for _ in 0..24 {
            d.step_physics(1.0 / 120.0);
        } // ~0,37 s lançado
        let released = d.pose.right_hand;
        assert!(
            released.x > armed.x + 55.0,
            "lançou p/ frente: armado {armed:?} solto {released:?}"
        );
        assert!(
            released.y < armed.y - 18.0,
            "lançou p/ cima: armado {armed:?} solto {released:?}"
        );
    }

    #[test]
    fn escalar_sobe_desce_e_pousa_de_pe() {
        let mut c = hero();
        c.climb_vy = -120.0;
        c.set_action(Action::Climb);
        for _ in 0..240 {
            c.step_physics(1.0 / 120.0);
        } // 2 s subindo
        assert!(
            !c.grounded && c.pos.y < c.ground_y - 200.0,
            "subiu a parede: y={}",
            c.pos.y
        );
        assert!(
            c.pose.right_hand.y < c.pose.shoulder.y + 10.0
                || c.pose.left_hand.y < c.pose.shoulder.y + 10.0,
            "mão agarrando acima do ombro"
        );
        // Parado na parede (move_vy 0): não cai nem sobe.
        let y_hold = c.pos.y;
        c.climb_vy = 0.0;
        for _ in 0..120 {
            c.step_physics(1.0 / 120.0);
        }
        assert!(
            (c.pos.y - y_hold).abs() < 25.0,
            "segurou na parede: {} -> {}",
            y_hold,
            c.pos.y
        );
        // Descendo até o chão: pousa de pé em Idle.
        c.climb_vy = 160.0;
        for _ in 0..360 {
            c.step_physics(1.0 / 120.0);
        }
        assert!(
            c.grounded && c.action == Action::Idle,
            "desceu e ficou de pé"
        );
        assert!((c.pos.y - c.ground_y).abs() < 0.01);
        // Soltar a parede no alto (trocar de ação) = cair.
        let mut d = hero();
        d.climb_vy = -140.0;
        d.set_action(Action::Climb);
        for _ in 0..180 {
            d.step_physics(1.0 / 120.0);
        }
        let y_top = d.pos.y;
        d.set_action(Action::Idle);
        for _ in 0..60 {
            d.step_physics(1.0 / 120.0);
        }
        assert!(
            d.pos.y > y_top + 30.0,
            "soltou e caiu: {y_top} -> {}",
            d.pos.y
        );
    }

    #[test]
    fn ragdoll_lancado_gira_e_assenta_no_pouso() {
        let mut c = hero();
        c.apply_damage(22.0, Vec2::new(420.0, -380.0));
        assert!(
            c.body_ang_vel > 0.5,
            "giro do lançamento: {}",
            c.body_ang_vel
        );
        let mut max_angle = 0.0f32;
        for _ in 0..240 {
            c.step_physics(1.0 / 120.0);
            max_angle = max_angle.max(c.body_angle.abs());
        }
        assert!(max_angle > 0.35, "corpo girou no ar: {max_angle}");
        assert!(
            c.grounded && c.body_angle.abs() < 0.05,
            "assentou no pouso: {}",
            c.body_angle
        );
        // KO lançado gira mais que golpe comum de mesmo impulso.
        let mut k = hero();
        k.hp = 10.0;
        k.apply_damage(22.0, Vec2::new(420.0, -380.0));
        assert!(
            k.is_ko() && k.body_ang_vel > c.body_ang_vel.max(1.4),
            "KO mole gira mais: {}",
            k.body_ang_vel
        );
    }

    #[test]
    fn vento_forte_empurra_e_inclina_mas_nao_quem_corre() {
        let mut c = hero();
        c.scene_wind = Vec2::new(-650.0, 0.0);
        let x0 = c.pos.x;
        for _ in 0..240 {
            c.step_physics(1.0 / 120.0);
        }
        assert!(
            c.pos.x < x0 - 16.0,
            "rajada arrastou parado: {x0} -> {}",
            c.pos.x
        );
        assert!(
            c.pose.torso_angle < -0.08,
            "tronco inclinado no vento: {}",
            c.pose.torso_angle
        );
        // Vento fraco não arrasta ninguém.
        let mut d = hero();
        d.scene_wind = Vec2::new(-120.0, 0.0);
        for _ in 0..240 {
            d.step_physics(1.0 / 120.0);
        }
        assert!(
            (d.pos.x - 400.0).abs() < 1.0,
            "vento fraco mexeu: {}",
            d.pos.x
        );
        // Correndo contra o vento, quem manda é a corrida.
        let mut r = hero();
        r.scene_wind = Vec2::new(-650.0, 0.0);
        r.set_action(Action::Run);
        r.vel.x = 300.0;
        for _ in 0..120 {
            r.step_physics(1.0 / 120.0);
        }
        assert!(r.pos.x > 640.0, "corrida venceu o vento: {}", r.pos.x);
    }

    #[test]
    fn blast_carrega_e_dispara_e_shield_cruza_os_bracos() {
        let mut c = hero();
        c.set_action(Action::Blast);
        for _ in 0..30 {
            c.step_physics(1.0 / 120.0);
        } // 0,25 s carregando
        let charged = c.pose.right_hand;
        for _ in 0..24 {
            c.step_physics(1.0 / 120.0);
        } // ~0,45 s disparou
        let fired = c.pose.right_hand;
        assert!(
            fired.x > charged.x + 45.0,
            "braços esticaram no disparo: carregado {charged:?} disparado {fired:?}"
        );
        assert!(c.pose.left_hand.x > c.pos.x + 40.0, "duas mãos à frente");
        // Blast é temporal: volta sozinho para Idle.
        for _ in 0..120 {
            c.step_physics(1.0 / 120.0);
        }
        assert_eq!(c.action, Action::Idle);
        // Shield: braços cruzados à frente do peito, aura sobe.
        let mut d = hero();
        d.set_action(Action::Shield);
        for _ in 0..120 {
            d.step_physics(1.0 / 120.0);
        }
        assert_eq!(d.action, Action::Shield, "escudo dura até trocar");
        assert!(
            d.pose.right_hand.x > d.pos.x + 26.0 && d.pose.left_hand.x > d.pos.x + 26.0,
            "mãos segurando a bolha: {:?} {:?}",
            d.pose.left_hand,
            d.pose.right_hand
        );
        assert!(d.aura_level > 0.5, "aura do escudo: {}", d.aura_level);
    }

    #[test]
    fn terreno_gelo_desliza_lama_prende_agua_amortece() {
        // Gelo: acelera deslizando (demora a chegar na velocidade).
        let mut gelo = hero();
        gelo.terrain_traction = 0.10;
        gelo.terrain_speed_factor = 1.05;
        gelo.desired_vx = 320.0;
        gelo.set_action(Action::Run);
        for _ in 0..60 {
            gelo.step_physics(1.0 / 120.0);
        }
        assert!(
            gelo.vel.x > 60.0 && gelo.vel.x < 190.0,
            "gelo acelera deslizando: {}",
            gelo.vel.x
        );
        // Lama: alvo cortado, velocidade cai rápido e afunda.
        let mut lama = hero();
        lama.terrain_traction = 2.6;
        lama.terrain_speed_factor = 0.38;
        lama.terrain_sink = 27.0;
        lama.desired_vx = 320.0;
        lama.vel.x = 320.0;
        lama.set_action(Action::Run);
        for _ in 0..60 {
            lama.step_physics(1.0 / 120.0);
        }
        assert!(
            lama.vel.x < 150.0,
            "lama cortou a velocidade: {}",
            lama.vel.x
        );
        assert!(
            lama.pose.hip.y > hero().pose.hip.y + 15.0,
            "lama afunda o corpo"
        );
        // Knockback no gelo atravessa; na lama para.
        let slide = |traction: f32| {
            let mut c = hero();
            c.terrain_traction = traction;
            c.vel.x = 380.0;
            c.set_action(Action::HitReact);
            let x0 = c.pos.x;
            for _ in 0..120 {
                c.step_physics(1.0 / 120.0);
            }
            c.pos.x - x0
        };
        assert!(
            slide(0.10) > slide(2.6) + 180.0,
            "gelo desliza muito mais que lama"
        );
        // Água: queda amortecida pelo arrasto + empuxo.
        let fall = |sub: f32| {
            let mut c = hero();
            c.pos.y = 260.0;
            c.grounded = false;
            c.water_submersion = sub;
            c.vel.y = 620.0;
            for _ in 0..18 {
                c.step_physics(1.0 / 120.0);
            }
            c.vel.y
        };
        assert!(fall(1.0) < fall(0.0) - 260.0, "água amortece a queda");
    }
    #[test]
    fn plataforma_carrega_pousa_e_sair_da_borda_cai() {
        // Em cima da plataforma móvel: é carregado pela
        // velocidade dela sem andar.
        let mut c = hero();
        c.pos = Vec2::new(400.0, 400.0);
        c.support_y = 400.0;
        c.support_vel = Vec2::new(150.0, 0.0);
        c.grounded = true;
        for _ in 0..120 {
            c.step_physics(1.0 / 120.0);
        }
        assert!(c.pos.x > 520.0, "carregado pela plataforma: {}", c.pos.x);
        assert!((c.pos.y - 400.0).abs() < 0.01 && c.grounded);
        // Plataforma some (quebrou/saiu da borda): cai até o chão.
        c.support_y = f32::INFINITY;
        c.support_vel = Vec2::ZERO;
        for _ in 0..240 {
            c.step_physics(1.0 / 120.0);
        }
        assert!(
            c.grounded && (c.pos.y - c.ground_y).abs() < 0.01,
            "caiu até o chão: {}",
            c.pos.y
        );
        // Caindo sobre a plataforma: pousa nela, não atravessa.
        let mut d = hero();
        d.pos = Vec2::new(400.0, 300.0);
        d.grounded = false;
        d.vel.y = 500.0;
        d.support_y = 420.0;
        for _ in 0..240 {
            d.step_physics(1.0 / 120.0);
        }
        assert!(
            d.grounded && (d.pos.y - 420.0).abs() < 0.01,
            "pousou na plataforma: {}",
            d.pos.y
        );
    }
    #[test]
    fn profundidade_escala_nevoa_e_troca_suave() {
        let mut c = hero();
        assert!(
            (c.depth_scale() - 1.0).abs() < 0.001,
            "plano histórico = 1x"
        );
        assert_eq!(c.depth_fog(), 0.0);
        c.set_depth_target(0.0);
        // Troca suave: em 0,5 s ainda está a caminho, sem teleporte.
        for _ in 0..60 {
            c.step_physics(1.0 / 120.0);
        }
        assert!(
            c.depth > 0.2 && c.depth < 0.45,
            "a caminho do fundo: {}",
            c.depth
        );
        for _ in 0..240 {
            c.step_physics(1.0 / 120.0);
        }
        assert!(c.depth < 0.01, "chegou ao fundo: {}", c.depth);
        assert!(
            c.depth_scale() < 0.72 && c.depth_fog() > 0.25,
            "fundo menor e com névoa"
        );
        assert!(c.depth_ground_offset() < -30.0, "fundo pisa mais alto");
        c.set_depth_target(1.0);
        for _ in 0..360 {
            c.step_physics(1.0 / 120.0);
        }
        assert!(
            c.depth > 0.99 && c.depth_scale() > 1.28,
            "frente maior: {}",
            c.depth_scale()
        );
        assert!(c.depth_ground_offset() > 30.0 && c.depth_fog() == 0.0);
        c.set_depth_target(f32::NAN);
        assert_eq!(c.depth_target, 1.0, "NaN não envenena o plano");
    }
}
