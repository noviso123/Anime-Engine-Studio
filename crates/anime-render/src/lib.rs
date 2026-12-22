use anime_audio::{
    analyze_lipsync, apply_dsp, ducking_envelope, load_wav_mono, normalize_voice_level, pan_from_x,
    resample_linear, run_tts_command, synth_anime_bgm_with_rain, synth_sfx,
    synthesize_windows_tts_with_voice, AudioTrack, SfxKind, TtsVoiceProfile, VoiceDsp, VoiceGender,
    SAMPLE_RATE,
};
use anime_catalog::{AnimationPreset, CatalogStore, CharacterPreset, ScenarioPreset, VoicePreset};
use anime_core::{Color, Vec2, Viseme, DEFAULT_FPS, PHYSICS_SUBSTEPS};
use anime_fx::{
    carry_speed_factor, render_frame_with_props, throw_velocity, ActorTarget, BodyKind, BodyTarget,
    Camera, CameraMode, CosmosWorld, DestructionParams, DestructionWorld, EnvironmentWorld,
    FxSystem, HouseSite, LandedOn, MasonAction, Physics3DWorld, PhysicsWorld, ProjectileHit,
    ProjectileWorld, PropWorld, Rocket, RocketEnv, RocketMode, RopeKind, RopeWorld, SceneParams,
    SkyWorld, SpriteRig, StreetObjectKind, TerrainKind, Vehicle,
};
use anime_rig::{carry_anchor, Action, CharacterConfig, CharacterState, VisualStyle};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use tiny_skia::Pixmap;

/// Ator do roteiro. Campos de aparência/voz são opcionais: com
/// `character_preset`/`voice_preset` eles vêm do catálogo, e um campo
/// explícito no roteiro sempre vence o preset.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScriptActor {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<VisualStyle>,
    pub x: f32,
    pub facing: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_cape: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dsp: Option<VoiceDsp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_color: Option<[u8; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary_color: Option<[u8; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hair_color: Option<[u8; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skin_color: Option<[u8; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aura_color: Option<[u8; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height_scale: Option<f32>,
    /// ID de preset da categoria `characters` (ex.: "c000001").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub character_preset: Option<String>,
    /// ID de preset da categoria `voices` (ex.: "v000001").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_preset: Option<String>,
    /// Nome da voz para o placeholder {voice} do tts_command (ex.:
    /// "faber"/"cadu" do Piper). Sem ele, vale a voz do preset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tts_voice: Option<String>,
    #[serde(default)]
    pub sprite_dir: Option<String>,
    /// Plano de profundidade inicial (K3): 0 fundo, 0,5 histórico,
    /// 1 frente. Sem ele, 0,5.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<f32>,
}

/// Tipo de destruição disparada por um evento do roteiro (item 10A).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DestructionKind {
    /// Onda de choque com raio/força no ponto (ou no ator).
    #[default]
    Blast,
    /// Explosão: força maior, flash e cratera se perto do chão.
    Explosion,
    /// Derruba o prédio de pé mais perto do ponto/ator.
    Collapse,
}

/// Destruição do cenário num evento: `x`/`y` em coordenadas do
/// roteiro (sem eles, vale a posição do ator do evento).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ScriptDestruction {
    #[serde(default)]
    pub kind: DestructionKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f32>,
    #[serde(default = "default_blast_radius")]
    pub radius: f32,
    #[serde(default = "default_blast_force")]
    pub force: f32,
}
fn default_blast_radius() -> f32 {
    320.0
}
fn default_blast_force() -> f32 {
    2.2
}

/// Evento do céu (C2): dissipar nuvem / chamar o raio da tempestade.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SkyKind {
    /// Rasga/dissipa as nuvens no ponto (sem x/y: nuvem mais perto
    /// do ator). Tempestade atingida solta raio e a chuva dela para.
    #[default]
    DissipateCloud,
    /// Raio direto da nuvem de tempestade mais perto do ponto.
    Lightning,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ScriptSky {
    #[serde(default)]
    pub kind: SkyKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f32>,
    #[serde(default = "default_blast_radius")]
    pub radius: f32,
    #[serde(default = "default_blast_force")]
    pub force: f32,
}

/// Evento cósmico (E1/E2/E4): lançar ao espaço, quebrar a Lua,
/// chuva de meteoros ou voltar à Terra.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CosmosKind {
    /// Sobe rua → nuvens → estratosfera → espaço sem corte:
    /// céu escurece, ar rareia, gravidade cai, atores flutuam.
    #[default]
    LaunchToSpace,
    /// Golpe na Lua: integridade cai, rachaduras e fragmentos
    /// em órbita; força ~2.5 quebra a Lua inteira.
    DestroyMoon,
    /// Golpe no Sol: integridade cai, labaredas violentas e
    /// plasma arrancado; força ~3,4 explode (supernova).
    DestroySun,
    /// Supernova garantida: flash, onda de choque/ calor que
    /// empurra atores e escombros, mundo escurece para sempre.
    Supernova,
    /// Reacende o Sol apagado/ferido: plasma volta, integridade
    /// sobe com o tempo e a luz retorna como amanhecer.
    ReigniteSun,
    /// Asteroides cruzando o quadro com rastro.
    MeteorShower,
    /// Desce de volta: gravidade e chão retornam gradualmente.
    ReturnToEarth,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ScriptCosmos {
    #[serde(default)]
    pub kind: CosmosKind,
    #[serde(default = "default_blast_force")]
    pub force: f32,
}

/// Evento de construção/interior (pedidos 22h31/22h33): levantar a
/// casa tijolo a tijolo, entrar (porta + corte transversal com
/// interior mobiliado) ou sair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ConstructionKind {
    /// Começa a obra: fundação → tijolos → vigas → telhas → pintura.
    #[default]
    BuildHouse,
    /// Parede MANUAL do pedreiro (06h32): o ator do evento
    /// busca tijolo, carrega, pega argamassa, assenta, bate e
    /// confere nível; `seconds` = ritmo por tijolo. Nada de poder.
    BuildWallByHand,
    /// Porta abre e a fachada some revelando o interior aceso.
    EnterHouse,
    /// Fachada volta e a porta fecha.
    ExitHouse,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ScriptConstruction {
    #[serde(default)]
    pub kind: ConstructionKind,
    /// Centro da casa em coordenadas do roteiro (sem ele: ator).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f32>,
    /// Duração da obra em segundos de cena (BuildHouse).
    #[serde(default = "default_build_seconds")]
    pub seconds: f32,
    /// Fileiras já assentadas antes da cena (BuildWallByHand):
    /// ele continua a parede alta, com andaime.
    #[serde(default)]
    pub rows: usize,
}
fn default_build_seconds() -> f32 {
    14.0
}

/// Evento de veículo (pedido 22h31 + física P3): estacionar o
/// carro na cena, entrar (motorista/passageiro), dirigir com
/// acelerador, frear, buzinar e sair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum VehicleKind {
    /// Carro aparece estacionado em `x` (sem ele: no ator).
    #[default]
    SpawnCar,
    /// Ator entra: primeiro vira motorista, segundo passageiro.
    EnterCar,
    /// Acelerador `throttle` -1..=1 (negativo = ré).
    Drive,
    /// Freio forte até parar (derrapa se vier rápido).
    Brake,
    /// Buzina com anéis sonoros.
    Honk,
    /// Ator sai do carro e volta ao chão.
    ExitCar,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ScriptVehicle {
    #[serde(default)]
    pub kind: VehicleKind,
    /// Posição do carro no SpawnCar (sem ele: ator).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f32>,
    /// Acelerador do Drive: -1 (ré) ..= 1 (total).
    #[serde(default = "default_throttle")]
    pub throttle: f32,
}
fn default_throttle() -> f32 {
    0.8
}

/// Evento de foguete (E5): estacionar, entrar (piloto/passageiro
/// nas janelas), ignição com propulsão sincronizada à altitude do
/// cosmos, manobra de impulso no espaço, pouso guiado na Lua ou
/// de volta na Terra e sair. Destrutível por `destruction`/golpe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RocketKind {
    /// Foguete aparece estacionado em `x` (sem ele: no ator).
    #[default]
    SpawnRocket,
    /// Ator entra: primeiro piloto, segundo passageiro.
    EnterRocket,
    /// Ignição/decolagem com `throttle` 0..=1 (da rua ou da Lua).
    Ignite,
    /// Acelerador `throttle` + inclinação `tilt` em voo.
    Thrust,
    /// Impulso de manobra no espaço: `force` + giro `tilt`.
    Maneuver,
    /// Pouso guiado na Lua (ela se aproxima e vira superfície).
    LandMoon,
    /// Retorno guiado: desce a altitude e pousa na plataforma.
    LandEarth,
    /// Ator sai (rua, superfície lunar ou flutuando).
    ExitRocket,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ScriptRocket {
    #[serde(default)]
    pub kind: RocketKind,
    /// Posição do foguete no SpawnRocket (sem ele: ator).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f32>,
    /// Acelerador do motor: 0 (desligado) ..= 1 (total).
    #[serde(default = "default_rocket_throttle")]
    pub throttle: f32,
    /// Inclinação alvo do nariz em radianos (-1,1..=1,1).
    #[serde(default)]
    pub tilt: f32,
    /// Força do impulso de manobra (válido 0–12).
    #[serde(default = "default_blast_force")]
    pub force: f32,
}
fn default_rocket_throttle() -> f32 {
    1.0
}

/// Saúde do ator (item 12): dano/cura/reviver pelo roteiro, além
/// do dano automático de soco/chute/explosão/queda. `amount` em
/// pontos de HP (máximo 100): Damage tira, Heal devolve (não
/// acorda KO), Revive levanta do KO com esse HP.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HealthKind {
    #[default]
    Damage,
    Heal,
    Revive,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ScriptHealth {
    #[serde(default)]
    pub kind: HealthKind,
    #[serde(default = "default_health_amount")]
    pub amount: f32,
}
fn default_health_amount() -> f32 {
    20.0
}

/// Objetos físicos da rua (P1/P5): corpos rígidos com massa,
/// impulso, atrito, empilhamento e dormência. Caixa quebra em
/// tábuas, barril vermelho explode em cadeia, bola quica e rola.
/// Soco/chute/explosão e o ator correndo empurram de verdade.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PhysicsKind {
    #[default]
    SpawnCrate,
    SpawnBarrel,
    SpawnBall,
    SpawnPlank,
    /// Pirâmide de caixas com `count` andares (base = count).
    SpawnStack,
    /// Impulso radial no ponto (x/y ou ator): força `force`.
    Impulse,
    /// Remove todos os objetos físicos da cena.
    Clear,
    /// Agarrar (P2): o ator do evento pega o objeto livre mais
    /// perto da frente dele (ou do ponto x/y, se dado) e passa
    /// a carregá-lo nas mãos. Longe demais = não agarra nada.
    Grab,
    /// Arremessar (P2): solta o objeto carregado com velocidade
    /// ∝ `force`/massa na direção `vx`/`vy` (sem eles: para a
    /// frente e para cima, no facing do ator), com giro.
    Throw,
    /// Soltar (P2): larga o objeto carregado, que cai com a
    /// gravidade herdando um pouco do embalo do ator.
    Drop,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ScriptPhysics {
    #[serde(default)]
    pub kind: PhysicsKind,
    /// Centro do objeto/impulso (sem ele: na frente do ator).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f32>,
    /// Altura do centro (sem ele: nasce apoiado no chão).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f32>,
    /// Velocidade inicial px/s do roteiro.
    #[serde(default)]
    pub vx: f32,
    #[serde(default)]
    pub vy: f32,
    /// Andares da pilha (SpawnStack, 1–6).
    #[serde(default = "default_stack_rows")]
    pub count: usize,
    /// Força do Impulse (0–12, igual à destruição).
    #[serde(default = "default_blast_force")]
    pub force: f32,
    /// Raio do Impulse.
    #[serde(default = "default_blast_radius")]
    pub radius: f32,
}
fn default_stack_rows() -> usize {
    3
}

/// Projéteis e escudo de energia (P6): esfera com trajetória,
/// ricochete e rastro; escudo reflete de volta para quem
/// atirou gastando integridade até quebrar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ProjectileKind {
    /// Dispara uma esfera das mãos do ator na direção
    /// `vx`/`vy` (sem eles: para a frente, no facing).
    #[default]
    Fire,
    /// Rajada em leque com `count` esferas (força dividida).
    Volley,
    /// Liga a bolha de escudo do ator (reflete projéteis).
    Shield,
    /// Desliga o escudo (regenera mais rápido desligado).
    DropShield,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ScriptProjectile {
    #[serde(default)]
    pub kind: ProjectileKind,
    /// Velocidade inicial px/s (sem ela: frente do ator).
    #[serde(default)]
    pub vx: f32,
    #[serde(default)]
    pub vy: f32,
    /// Força 0–12: dano, impulso e gasto do escudo.
    #[serde(default = "default_blast_force")]
    pub force: f32,
    /// Esferas da rajada (Volley, 1–12).
    #[serde(default = "default_volley_count")]
    pub count: usize,
}
fn default_volley_count() -> usize {
    5
}

/// Terreno vivo (P7/P8): zona de água com empuxo/respingo, gelo
/// escorregadio que racha e quebra, lama que prende e afunda.
/// Vale para personagem e objeto físico; golpe/explosão no
/// terreno danifica a zona (gelo quebra de verdade).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum EnvironmentKind {
    /// Lagoa/poça funda: andar devagar submerso, objeto boia.
    #[default]
    Water,
    /// Placa de gelo: desliza, acelera e freia sem tração.
    Ice,
    /// Lamaçal: velocidade cortada, corpo afunda, pulo pesado.
    Mud,
    /// Rio com profundidade e correnteza `flow` px/s: leva
    /// objeto boiando e empurra quem atravessa.
    River,
    /// Ponte de madeira em arco sobre o rio: travessia seca.
    Bridge,
    /// Cachoeira: penhasco, cortina caindo, bacia com espuma;
    /// `flow` é a força da queda e a direção da saída.
    Waterfall,
    /// Remove todas as zonas de terreno.
    Clear,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ScriptEnvironment {
    #[serde(default)]
    pub kind: EnvironmentKind,
    /// Centro da zona (sem ele: ator do evento).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f32>,
    /// Largura da zona em px do roteiro (120–1600).
    #[serde(default = "default_zone_width")]
    pub width: f32,
    /// Profundidade em px do roteiro (10–150): superfície da
    /// água e afundamento da lama saem daqui.
    #[serde(default = "default_zone_depth")]
    pub depth: f32,
    /// Correnteza do rio em px/s com sinal (River, ±420).
    #[serde(default = "default_river_flow")]
    pub flow: f32,
}
fn default_river_flow() -> f32 {
    165.0
}
fn default_zone_width() -> f32 {
    440.0
}
fn default_zone_depth() -> f32 {
    70.0
}

/// Cordas, correntes e plataformas (P9/P8): pêndulo Verlet com
/// peso que balança/corta/despenca e plataforma móvel que
/// carrega quem está em cima, racha e quebra.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RopeEventKind {
    /// Corda pendurada em `x`/`y` (âncora; sem eles: acima do
    /// ator) com `length` px e peso `force`×10 kg na ponta.
    #[default]
    SpawnRope,
    /// Corrente de elos: pesada, vento quase não mexe, golpe
    /// comum não rompe (só corte/explosão forte).
    SpawnChain,
    /// Plataforma móvel centrada em `x`/`y`, largura `length`,
    /// vai-e-vem de `range` px a `speed` px/s (`vertical` sobe
    /// e desce como elevador).
    SpawnPlatform,
    /// Empurra o balanço da corda mais perto do ator (`force`
    /// com sinal = direção).
    Swing,
    /// Corta a corda mais perto do ator: peso despenca.
    Cut,
    /// Quebra a plataforma mais perto do ator (cai girando).
    BreakPlatform,
    /// Remove cordas e plataformas da cena.
    Clear,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ScriptRope {
    #[serde(default)]
    pub kind: RopeEventKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f32>,
    /// Comprimento da corda ou largura da plataforma (80–560).
    #[serde(default = "default_rope_length")]
    pub length: f32,
    /// Peso da ponta (×10 kg) ou força do balanço (0–12).
    #[serde(default = "default_blast_force")]
    pub force: f32,
    /// Amplitude do vai-e-vem da plataforma (0–420).
    #[serde(default)]
    pub range: f32,
    /// Velocidade máxima da plataforma (0–420 px/s).
    #[serde(default = "default_platform_speed")]
    pub speed: f32,
    /// Plataforma vertical (elevador) em vez de horizontal.
    #[serde(default)]
    pub vertical: bool,
}
fn default_rope_length() -> f32 {
    320.0
}
fn default_platform_speed() -> f32 {
    140.0
}

/// Objetos de rua vivos (P5): hidrante, semáforo, poste de
/// luz, placa, lixeira e árvore — interativos e destrutíveis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PropEventKind {
    /// Hidrante em `x`: `Toggle` abre/fecha o jato que empurra
    /// quem estiver no arco; quebrado vira chafariz.
    #[default]
    SpawnHydrant,
    /// Semáforo em `x`: cicla verde/amarelo/vermelho sozinho;
    /// `Toggle` avança o estado.
    SpawnTrafficLight,
    /// Poste de luz em `x` (nasce aceso, cone no chão);
    /// `Toggle` acende/apaga, dano faz piscar.
    SpawnStreetLamp,
    /// Placa de PARE em `x`; `Toggle`/golpe gira no poste.
    SpawnSign,
    /// Lixeira em `x`; `Toggle` tomba espalhando lixo (de
    /// novo levanta, o lixo fica).
    SpawnTrashCan,
    /// Árvore em `x`: balança no vento, solta folha, cai.
    SpawnTree,
    /// Interage com o objeto mais perto de `x` (sem `x`: ator).
    Toggle,
    /// Remove os objetos de rua da cena.
    Clear,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ScriptProp {
    #[serde(default)]
    pub kind: PropEventKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f32>,
    /// Direção que o objeto encara: 1 direita, -1 esquerda
    /// (jato do hidrante, braço do poste, lado da queda).
    #[serde(default = "default_prop_dir")]
    pub dir: f32,
}
fn default_prop_dir() -> f32 {
    1.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScriptEvent {
    pub time: f32,
    pub actor: String,
    /// Ação explícita; sem ela vale a do `animation_preset`, senão Idle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<Action>,
    /// ID de preset da categoria `animations` (ex.: "a000004").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animation_preset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub move_vx: Option<f32>,
    /// Velocidade vertical do roteiro (P2): na ação `Climb` é a
    /// velocidade de escalada (negativo sobe a parede, positivo
    /// desce); fora dela, ignorado.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub move_vy: Option<f32>,
    #[serde(default)]
    pub say: Option<String>,
    #[serde(default)]
    pub wav_path: Option<String>,
    #[serde(default)]
    pub sfx: Option<SfxKind>,
    #[serde(default)]
    pub speed_lines: Option<f32>,
    #[serde(default)]
    pub impact_flash: Option<f32>,
    #[serde(default)]
    pub camera: Option<CameraMode>,
    /// Órbita suave da câmera -1..=1 (giro ao redor da cena,
    /// planos em parallax contrário, volume 2.5D).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_orbit: Option<f32>,
    /// Destruição do cenário disparada neste evento (item 10A).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destruction: Option<ScriptDestruction>,
    /// Evento do céu: dissipar nuvem / raio (camadas C1/C2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sky: Option<ScriptSky>,
    /// Evento cósmico: espaço / Lua destrutível / meteoros (E1/E2/E4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cosmos: Option<ScriptCosmos>,
    /// Construção/interior: construir a casa, entrar ou sair.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub construction: Option<ScriptConstruction>,
    /// Veículo: estacionar, entrar, dirigir, frear, buzinar, sair.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vehicle: Option<ScriptVehicle>,
    /// Foguete: estacionar, entrar, ignição, manobra, pousos, sair.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rocket: Option<ScriptRocket>,
    /// Saúde: dano/cura/reviver do ator deste evento (item 12).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health: Option<ScriptHealth>,
    /// Objetos físicos: caixa/barril/bola/pilha/impulso (P1/P5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub physics: Option<ScriptPhysics>,
    /// Projéteis/escudo de energia (P6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projectile: Option<ScriptProjectile>,
    /// Terreno vivo: água/gelo/lama (P7/P8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<ScriptEnvironment>,
    /// Cordas/correntes/plataformas móveis (P9/P8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rope: Option<ScriptRope>,
    /// Objetos de rua vivos (P5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prop: Option<ScriptProp>,
    /// Plano de profundidade alvo do ator (K3): 0 fundo .. 1 frente.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EpisodeScript {
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub duration: f32,
    pub actors: Vec<ScriptActor>,
    pub events: Vec<ScriptEvent>,
    /// Diretório dos catálogos (relativo ao diretório de trabalho ou
    /// absoluto). Padrão: "catalogs".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_dir: Option<String>,
    /// ID de preset da categoria `scenarios` (ex.: "s000001").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scenario_preset: Option<String>,
    /// ID de preset da categoria `buildings` (ex.: "bd000010"):
    /// escala/resistência dos prédios destrutíveis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub building_preset: Option<String>,
    /// ID de preset da categoria `destruction_physics`
    /// (ex.: "dp000010"): força/escombros/tremor da destruição.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destruction_preset: Option<String>,
    /// Permite dois atores com a mesma identidade de voz (padrão: proibido).
    #[serde(default, skip_serializing_if = "is_false")]
    pub allow_voice_reuse: bool,
    /// Comando TTS externo plugável com {text} {out} {voice} {rate}
    /// {pitch} (ex.: piper/espeak-ng). Sem ele, vale a variável de
    /// ambiente ANIME_TTS_COMMAND e, por fim, o SAPI do Windows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tts_command: Option<String>,
    /// BGM procedural ligada (padrão: sim).
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub bgm_enabled: bool,
    /// Volume da BGM na mixagem (padrão histórico: 0.75).
    #[serde(
        default = "default_bgm_volume",
        skip_serializing_if = "is_default_bgm_volume"
    )]
    pub bgm_volume: f32,
    /// Chuva ligada: ambiente do BGM e chuva visual quando não há
    /// scenario_preset mandando no clima (padrão: sim).
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub rain_enabled: bool,
    /// Volume dos SFX na mixagem (padrão histórico: 0.85).
    #[serde(
        default = "default_sfx_volume",
        skip_serializing_if = "is_default_sfx_volume"
    )]
    pub sfx_volume: f32,
    /// Volume das vozes na mixagem (padrão: 1.0).
    #[serde(
        default = "default_voice_volume",
        skip_serializing_if = "is_default_voice_volume"
    )]
    pub voice_volume: f32,
    /// Cenário 3D de verdade com personagem anime 2D dentro
    /// (rodada 29, decisão do Jhonatan). Padrão: desligado
    /// (cenário 2D/2.5D histórico, pixel igual).
    #[serde(default, skip_serializing_if = "is_false")]
    pub world_3d: bool,
}

fn default_true() -> bool {
    true
}
fn is_true(v: &bool) -> bool {
    *v
}
fn is_false(v: &bool) -> bool {
    !*v
}
fn default_bgm_volume() -> f32 {
    0.75
}
fn is_default_bgm_volume(v: &f32) -> bool {
    (*v - 0.75).abs() < f32::EPSILON
}
fn default_sfx_volume() -> f32 {
    0.85
}
fn is_default_sfx_volume(v: &f32) -> bool {
    (*v - 0.85).abs() < f32::EPSILON
}
fn default_voice_volume() -> f32 {
    1.0
}
fn is_default_voice_volume(v: &f32) -> bool {
    (*v - 1.0).abs() < f32::EPSILON
}

impl EpisodeScript {
    pub fn demo() -> Self {
        Self {
            title: "Duelo de Anime - Demo".to_string(),
            width: 1280,
            height: 720,
            fps: DEFAULT_FPS,
            duration: 6.0,
            actors: vec![
                ScriptActor {
                    id: "kaito".to_string(),
                    name: Some("Kaito".to_string()),
                    style: Some(VisualStyle::AnimeShonen),
                    x: 280.0,
                    facing: 1.0,
                    has_cape: Some(true),
                    dsp: Some(VoiceDsp {
                        pitch_ratio: 1.06,
                        drive: 0.05,
                        echo_delay_ms: 45.0,
                        echo_mix: 0.12,
                        gain: 1.0,
                    }),
                    primary_color: Some([230, 75, 45]),
                    secondary_color: Some([35, 55, 110]),
                    hair_color: Some([28, 32, 54]),
                    skin_color: Some([245, 206, 178]),
                    aura_color: Some([80, 195, 255]),
                    height_scale: None,
                    character_preset: None,
                    voice_preset: None,
                    tts_voice: None,
                    sprite_dir: None,
                    depth: None,
                },
                ScriptActor {
                    id: "ren".to_string(),
                    name: Some("Ren".to_string()),
                    style: Some(VisualStyle::Cartoon2D),
                    x: 980.0,
                    facing: -1.0,
                    has_cape: Some(false),
                    dsp: Some(VoiceDsp {
                        pitch_ratio: 0.86,
                        drive: 0.12,
                        echo_delay_ms: 60.0,
                        echo_mix: 0.16,
                        gain: 1.0,
                    }),
                    primary_color: Some([70, 165, 235]),
                    secondary_color: Some([45, 65, 110]),
                    hair_color: Some([65, 42, 24]),
                    skin_color: Some([255, 217, 65]),
                    aura_color: Some([255, 215, 70]),
                    height_scale: None,
                    character_preset: None,
                    voice_preset: None,
                    tts_voice: None,
                    sprite_dir: None,
                    depth: None,
                },
            ],
            events: vec![
                ScriptEvent {
                    time: 0.1,
                    actor: "kaito".to_string(),
                    action: Some(Action::PowerUp),
                    animation_preset: None,
                    move_vx: Some(0.0),
                    move_vy: None,
                    say: Some("Agora vamos ver o poder real!".to_string()),
                    wav_path: None,
                    sfx: Some(SfxKind::PowerAura),
                    speed_lines: Some(0.55),
                    impact_flash: None,
                    camera: None,
                    destruction: None,
                    sky: None,
                    cosmos: None,
                    construction: None,
                    vehicle: None,
                    rocket: None,
                    health: None,
                    physics: None,
                    projectile: None,
                    environment: None,
                    rope: None,
                    prop: None,
                    depth: None,
                    camera_orbit: None,
                },
                ScriptEvent {
                    time: 1.6,
                    actor: "kaito".to_string(),
                    action: Some(Action::Run),
                    animation_preset: None,
                    move_vx: Some(360.0),
                    move_vy: None,
                    say: None,
                    wav_path: None,
                    sfx: Some(SfxKind::Whoosh),
                    speed_lines: Some(0.85),
                    impact_flash: None,
                    camera: None,
                    destruction: None,
                    sky: None,
                    cosmos: None,
                    construction: None,
                    vehicle: None,
                    rocket: None,
                    health: None,
                    physics: None,
                    projectile: None,
                    environment: None,
                    rope: None,
                    prop: None,
                    depth: None,
                    camera_orbit: None,
                },
                ScriptEvent {
                    time: 2.3,
                    actor: "ren".to_string(),
                    action: Some(Action::Walk),
                    animation_preset: None,
                    move_vx: Some(-140.0),
                    move_vy: None,
                    say: Some("Nada mal!".to_string()),
                    wav_path: None,
                    sfx: Some(SfxKind::Footstep),
                    speed_lines: None,
                    impact_flash: None,
                    camera: None,
                    destruction: None,
                    sky: None,
                    cosmos: None,
                    construction: None,
                    vehicle: None,
                    rocket: None,
                    health: None,
                    physics: None,
                    projectile: None,
                    environment: None,
                    rope: None,
                    prop: None,
                    depth: None,
                    camera_orbit: None,
                },
                ScriptEvent {
                    time: 3.1,
                    actor: "kaito".to_string(),
                    action: Some(Action::Punch),
                    animation_preset: None,
                    move_vx: Some(40.0),
                    move_vy: None,
                    say: None,
                    wav_path: None,
                    sfx: Some(SfxKind::PunchImpact),
                    speed_lines: Some(1.0),
                    impact_flash: Some(0.95),
                    camera: None,
                    destruction: None,
                    sky: None,
                    cosmos: None,
                    construction: None,
                    vehicle: None,
                    rocket: None,
                    health: None,
                    physics: None,
                    projectile: None,
                    environment: None,
                    rope: None,
                    prop: None,
                    depth: None,
                    camera_orbit: None,
                },
                ScriptEvent {
                    time: 3.3,
                    actor: "ren".to_string(),
                    action: Some(Action::HitReact),
                    animation_preset: None,
                    move_vx: Some(260.0),
                    move_vy: None,
                    say: None,
                    wav_path: None,
                    sfx: Some(SfxKind::Explosion),
                    speed_lines: Some(0.4),
                    impact_flash: None,
                    camera: None,
                    destruction: None,
                    sky: None,
                    cosmos: None,
                    construction: None,
                    vehicle: None,
                    rocket: None,
                    health: None,
                    physics: None,
                    projectile: None,
                    environment: None,
                    rope: None,
                    prop: None,
                    depth: None,
                    camera_orbit: None,
                },
                ScriptEvent {
                    time: 4.1,
                    actor: "kaito".to_string(),
                    action: Some(Action::Jump),
                    animation_preset: None,
                    move_vx: Some(-110.0),
                    move_vy: None,
                    say: None,
                    wav_path: None,
                    sfx: Some(SfxKind::Whoosh),
                    speed_lines: None,
                    impact_flash: None,
                    camera: None,
                    destruction: None,
                    sky: None,
                    cosmos: None,
                    construction: None,
                    vehicle: None,
                    rocket: None,
                    health: None,
                    physics: None,
                    projectile: None,
                    environment: None,
                    rope: None,
                    prop: None,
                    depth: None,
                    camera_orbit: None,
                },
                ScriptEvent {
                    time: 4.9,
                    actor: "ren".to_string(),
                    action: Some(Action::Idle),
                    animation_preset: None,
                    move_vx: Some(0.0),
                    move_vy: None,
                    say: None,
                    wav_path: None,
                    sfx: None,
                    speed_lines: None,
                    impact_flash: None,
                    camera: None,
                    destruction: None,
                    sky: None,
                    cosmos: None,
                    construction: None,
                    vehicle: None,
                    rocket: None,
                    health: None,
                    physics: None,
                    projectile: None,
                    environment: None,
                    rope: None,
                    prop: None,
                    depth: None,
                    camera_orbit: None,
                },
            ],
            catalog_dir: None,
            scenario_preset: None,
            building_preset: None,
            destruction_preset: None,
            allow_voice_reuse: false,
            tts_command: None,
            bgm_enabled: true,
            bgm_volume: default_bgm_volume(),
            rain_enabled: true,
            sfx_volume: default_sfx_volume(),
            voice_volume: default_voice_volume(),
            world_3d: false,
        }
    }

    pub fn load(path: &Path) -> Result<Self> {
        let content = std::fs::read_to_string(path)
            .with_context(|| format!("Failed to read script {}", path.display()))?;
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        let script: Self = if ext == "toml" {
            toml::from_str(&content)?
        } else {
            serde_json::from_str(&content)?
        };
        script.validate()?;
        Ok(script)
    }

    /// Valida o roteiro antes de renderizar, com erros claros em português.
    pub fn validate(&self) -> Result<()> {
        // Item 19 (robustez): tetos nomeados antes de alocar/renderizar.
        // Sem eles, width/fps/duration extremos viram OOM ou render
        // infinito em vez de erro claro para quem escreveu o roteiro.
        if self.width < 16 || self.width > 3840 || !self.width.is_multiple_of(2) {
            anyhow::bail!(
                "Roteiro inválido: largura (width={}) deve ser par entre 16 e 3840",
                self.width
            );
        }
        if self.height < 16 || self.height > 2160 || !self.height.is_multiple_of(2) {
            anyhow::bail!(
                "Roteiro inválido: altura (height={}) deve ser par entre 16 e 2160",
                self.height
            );
        }
        if self.fps == 0 || self.fps > 120 {
            anyhow::bail!(
                "Roteiro inválido: fps={} fora do válido (1 a 120)",
                self.fps
            );
        }
        if !self.duration.is_finite() || self.duration <= 0.0 || self.duration > 3600.0 {
            anyhow::bail!(
                "Roteiro inválido: duração (duration={}) deve estar entre 0 e 3600s",
                self.duration
            );
        }
        if self.actors.is_empty() || self.actors.len() > 64 {
            anyhow::bail!(
                "Roteiro inválido: número de atores ({}) fora do válido (1 a 64)",
                self.actors.len()
            );
        }
        if self.events.len() > 20_000 {
            anyhow::bail!(
                "Roteiro inválido: número de eventos ({}) acima do teto de 20000",
                self.events.len()
            );
        }
        for (nome, volume) in [
            ("bgm_volume", self.bgm_volume),
            ("sfx_volume", self.sfx_volume),
            ("voice_volume", self.voice_volume),
        ] {
            if !volume.is_finite() || !(0.0..=2.0).contains(&volume) {
                anyhow::bail!("Roteiro inválido: {nome}={volume} fora do válido (0 a 2)");
            }
        }
        let mut ids: HashSet<&str> = HashSet::new();
        for actor in &self.actors {
            if actor.id.trim().is_empty() {
                anyhow::bail!("Roteiro inválido: existe ator com id vazio");
            }
            if !ids.insert(actor.id.as_str()) {
                anyhow::bail!("Roteiro inválido: id de ator duplicado '{}'", actor.id);
            }
            // Ator pode nascer fora da tela (entra correndo), mas não
            // em coordenada absurda/NaN que envenena física e câmera.
            if !actor.x.is_finite()
                || !(-5000.0..=10000.0).contains(&actor.x)
                || !actor.facing.is_finite()
                || actor.facing == 0.0
                || actor.facing.abs() > 10.0
                || actor
                    .height_scale
                    .map(|v| !v.is_finite() || !(0.2..=3.0).contains(&v))
                    .unwrap_or(false)
                || actor
                    .depth
                    .map(|v| !v.is_finite() || !(0.0..=1.0).contains(&v))
                    .unwrap_or(false)
            {
                anyhow::bail!(
                    "Roteiro inválido: ator '{}' com posição/direção/escala fora do válido (x -5000 a 10000, facing diferente de zero até ±10, height_scale 0,2 a 3, depth 0 a 1)",
                    actor.id
                );
            }
            if let Some(dsp) = &actor.dsp {
                if !dsp.pitch_ratio.is_finite()
                    || !(0.25..=4.0).contains(&dsp.pitch_ratio)
                    || !dsp.drive.is_finite()
                    || !(0.0..=2.0).contains(&dsp.drive)
                    || !dsp.echo_delay_ms.is_finite()
                    || !(0.0..=2000.0).contains(&dsp.echo_delay_ms)
                    || !dsp.echo_mix.is_finite()
                    || !(0.0..=1.0).contains(&dsp.echo_mix)
                    || !dsp.gain.is_finite()
                    || !(0.0..=3.0).contains(&dsp.gain)
                {
                    anyhow::bail!(
                        "Roteiro inválido: DSP de voz do ator '{}' fora do válido (pitch 0,25–4, drive 0–2, eco 0–2000ms/0–1, gain 0–3)",
                        actor.id
                    );
                }
            }
        }
        for ev in &self.events {
            if !ids.contains(ev.actor.as_str()) {
                anyhow::bail!(
                    "Roteiro inválido: evento em {:.2}s referencia ator inexistente '{}'",
                    ev.time,
                    ev.actor
                );
            }
            if let Some(d) = &ev.destruction {
                if !d.radius.is_finite()
                    || d.radius <= 0.0
                    || d.radius > 2400.0
                    || !d.force.is_finite()
                    || d.force <= 0.0
                    || d.force > 12.0
                    || d.x.map(|v| !v.is_finite()).unwrap_or(false)
                    || d.y.map(|v| !v.is_finite()).unwrap_or(false)
                {
                    anyhow::bail!(
                        "Roteiro inválido: destruição do evento do ator '{}' em {:.2}s com raio/força fora do válido (raio 0–2400, força 0–12)",
                        ev.actor, ev.time
                    );
                }
            }
            if let Some(sk) = &ev.sky {
                if !sk.radius.is_finite()
                    || sk.radius <= 0.0
                    || sk.radius > 2400.0
                    || !sk.force.is_finite()
                    || sk.force <= 0.0
                    || sk.force > 12.0
                    || sk.x.map(|v| !v.is_finite()).unwrap_or(false)
                    || sk.y.map(|v| !v.is_finite()).unwrap_or(false)
                {
                    anyhow::bail!(
                        "Roteiro inválido: evento de céu do ator '{}' em {:.2}s com raio/força fora do válido (raio 0–2400, força 0–12)",
                        ev.actor, ev.time
                    );
                }
            }
            if let Some(cs) = &ev.cosmos {
                if !cs.force.is_finite() || cs.force <= 0.0 || cs.force > 12.0 {
                    anyhow::bail!(
                        "Roteiro inválido: evento cósmico do ator '{}' em {:.2}s com força fora do válido (0–12)",
                        ev.actor, ev.time
                    );
                }
            }
            if let Some(ct) = &ev.construction {
                if !ct.seconds.is_finite()
                    || ct.seconds <= 0.0
                    || ct.seconds > 120.0
                    || ct.x.map(|v| !v.is_finite()).unwrap_or(false)
                {
                    anyhow::bail!(
                        "Roteiro inválido: construção do evento do ator '{}' em {:.2}s com duração fora do válido (0–120s)",
                        ev.actor, ev.time
                    );
                }
            }
            if let Some(vh) = &ev.vehicle {
                if !vh.throttle.is_finite()
                    || vh.throttle < -1.0
                    || vh.throttle > 1.0
                    || vh.x.map(|v| !v.is_finite()).unwrap_or(false)
                {
                    anyhow::bail!(
                        "Roteiro inválido: veículo do evento do ator '{}' em {:.2}s com acelerador fora do válido (-1 a 1)",
                        ev.actor, ev.time
                    );
                }
            }
            if let Some(rk) = &ev.rocket {
                if !rk.throttle.is_finite()
                    || rk.throttle < 0.0
                    || rk.throttle > 1.0
                    || !rk.tilt.is_finite()
                    || rk.tilt < -1.2
                    || rk.tilt > 1.2
                    || !rk.force.is_finite()
                    || rk.force <= 0.0
                    || rk.force > 12.0
                    || rk.x.map(|v| !v.is_finite()).unwrap_or(false)
                {
                    anyhow::bail!(
                        "Roteiro inválido: foguete do evento do ator '{}' em {:.2}s com acelerador/inclinação/força fora do válido (acelerador 0–1, inclinação -1,2–1,2, força 0–12)",
                        ev.actor, ev.time
                    );
                }
            }
            if let Some(h) = &ev.health {
                if !h.amount.is_finite() || h.amount <= 0.0 || h.amount > 1000.0 {
                    anyhow::bail!(
                        "Roteiro inválido: saúde do evento do ator '{}' em {:.2}s com amount fora do válido (0–1000 HP)",
                        ev.actor, ev.time
                    );
                }
            }
            if let Some(ph) = &ev.physics {
                if !ph.vx.is_finite()
                    || ph.vx.abs() > 3000.0
                    || !ph.vy.is_finite()
                    || ph.vy.abs() > 3000.0
                    || !ph.force.is_finite()
                    || ph.force <= 0.0
                    || ph.force > 12.0
                    || !ph.radius.is_finite()
                    || ph.radius <= 0.0
                    || ph.radius > 2400.0
                    || ph.count == 0
                    || ph.count > 6
                    || ph.x.map(|v| !v.is_finite()).unwrap_or(false)
                    || ph.y.map(|v| !v.is_finite()).unwrap_or(false)
                {
                    anyhow::bail!(
                        "Roteiro inválido: física do evento do ator '{}' em {:.2}s fora do válido (velocidade ±3000, força 0–12, raio 0–2400, pilha 1–6)",
                        ev.actor, ev.time
                    );
                }
            }
            if let Some(pj) = &ev.projectile {
                if !pj.vx.is_finite()
                    || pj.vx.abs() > 3000.0
                    || !pj.vy.is_finite()
                    || pj.vy.abs() > 3000.0
                    || !pj.force.is_finite()
                    || pj.force <= 0.0
                    || pj.force > 12.0
                    || pj.count == 0
                    || pj.count > 12
                {
                    anyhow::bail!(
                        "Roteiro inválido: projétil do evento do ator '{}' em {:.2}s fora do válido (velocidade ±3000, força 0–12, rajada 1–12)",
                        ev.actor, ev.time
                    );
                }
            }
            if let Some(en) = &ev.environment {
                if !en.width.is_finite()
                    || en.width < 120.0
                    || en.width > 1600.0
                    || !en.depth.is_finite()
                    || en.depth < 10.0
                    || en.depth > 150.0
                    || !en.flow.is_finite()
                    || en.flow.abs() > 420.0
                    || en.x.map(|v| !v.is_finite()).unwrap_or(false)
                {
                    anyhow::bail!(
                        "Roteiro inválido: terreno do evento do ator '{}' em {:.2}s fora do válido (largura 120–1600, profundidade 10–150)",
                        ev.actor, ev.time
                    );
                }
            }
            if let Some(rp) = &ev.rope {
                if !rp.length.is_finite()
                    || rp.length < 80.0
                    || rp.length > 560.0
                    || !rp.force.is_finite()
                    || rp.force < -12.0
                    || rp.force > 12.0
                    || !rp.range.is_finite()
                    || rp.range < 0.0
                    || rp.range > 420.0
                    || !rp.speed.is_finite()
                    || rp.speed < 0.0
                    || rp.speed > 420.0
                    || rp.x.map(|v| !v.is_finite()).unwrap_or(false)
                    || rp.y.map(|v| !v.is_finite()).unwrap_or(false)
                {
                    anyhow::bail!(
                        "Roteiro inválido: corda/plataforma do evento do ator '{}' em {:.2}s fora do válido (comprimento 80–560, força -12–12, amplitude 0–420, velocidade 0–420)",
                        ev.actor, ev.time
                    );
                }
            }
            if let Some(pr) = &ev.prop {
                if !pr.dir.is_finite()
                    || pr.dir == 0.0
                    || pr.dir.abs() > 1.0
                    || pr.x.map(|v| !v.is_finite()).unwrap_or(false)
                {
                    anyhow::bail!(
                        "Roteiro inválido: objeto de rua do evento do ator '{}' em {:.2}s fora do válido (dir -1 ou 1)",
                        ev.actor, ev.time
                    );
                }
            }
            if ev
                .camera_orbit
                .map(|v| !v.is_finite() || !(-1.0..=1.0).contains(&v))
                .unwrap_or(false)
            {
                anyhow::bail!("Roteiro inválido: camera_orbit do evento do ator '{}' em {:.2}s fora do válido (-1 a 1)", ev.actor, ev.time);
            }
            if ev
                .depth
                .map(|v| !v.is_finite() || !(0.0..=1.0).contains(&v))
                .unwrap_or(false)
            {
                anyhow::bail!("Roteiro inválido: depth do evento do ator '{}' em {:.2}s fora do válido (0 fundo a 1 frente)", ev.actor, ev.time);
            }
            if ev
                .move_vy
                .map(|v| !v.is_finite() || v.abs() > 600.0)
                .unwrap_or(false)
            {
                anyhow::bail!("move_vy fora de -600..=600");
            }
            if ev
                .move_vx
                .map(|v| !v.is_finite() || v.abs() > 3000.0)
                .unwrap_or(false)
                || ev
                    .speed_lines
                    .map(|v| !v.is_finite() || !(0.0..=2.0).contains(&v))
                    .unwrap_or(false)
                || ev
                    .impact_flash
                    .map(|v| !v.is_finite() || !(0.0..=2.0).contains(&v))
                    .unwrap_or(false)
                || ev
                    .say
                    .as_deref()
                    .map(|t| t.chars().count() > 2000)
                    .unwrap_or(false)
            {
                anyhow::bail!(
                    "Roteiro inválido: evento do ator '{}' em {:.2}s fora do válido (move_vx ±3000, speed_lines/impact_flash 0–2, fala até 2000 caracteres)",
                    ev.actor, ev.time
                );
            }
            if !ev.time.is_finite() || ev.time < 0.0 || ev.time >= self.duration {
                anyhow::bail!(
                    "Roteiro inválido: evento do ator '{}' com tempo {:.2}s fora do episódio (0 até {:.2}s)",
                    ev.actor,
                    ev.time,
                    self.duration
                );
            }
        }
        check_voice_uniqueness(self, &HashMap::new())
    }

    pub fn save_json(&self, path: &Path) -> Result<()> {
        let s = serde_json::to_string_pretty(self)?;
        std::fs::write(path, s)?;
        Ok(())
    }
}

/// Identidade de voz de um ator, na ordem: voice_preset explícito, voz
/// travada do character_preset, character_preset (trava 1:1), wav_path
/// usado nos eventos dele, ou DSP+nome.
fn voice_identity(
    script: &EpisodeScript,
    actor: &ScriptActor,
    locked_voice_id: Option<&str>,
) -> String {
    if let Some(id) = &actor.voice_preset {
        return format!("preset de voz '{id}'");
    }
    if let Some(id) = locked_voice_id {
        return format!("preset de voz '{id}'");
    }
    if let Some(id) = &actor.character_preset {
        return format!("voz travada do personagem '{id}'");
    }
    if let Some(wav) = script
        .events
        .iter()
        .filter(|ev| ev.actor == actor.id)
        .find_map(|ev| ev.wav_path.as_deref())
    {
        return format!("arquivo de voz '{wav}'");
    }
    let dsp = actor.dsp.clone().unwrap_or_default();
    format!(
        "DSP+nome '{}' (pitch {:.2}, drive {:.2}, echo {:.0}ms/{:.2}, gain {:.2})",
        actor.name.as_deref().unwrap_or(&actor.id),
        dsp.pitch_ratio,
        dsp.drive,
        dsp.echo_delay_ms,
        dsp.echo_mix,
        dsp.gain
    )
}

/// Dois atores com a mesma identidade de voz no episódio é erro, salvo
/// `allow_voice_reuse`. `locked` traz a voz travada resolvida do
/// character_preset (ator -> voice_id), quando conhecida.
fn check_voice_uniqueness(script: &EpisodeScript, locked: &HashMap<String, String>) -> Result<()> {
    if script.allow_voice_reuse {
        return Ok(());
    }
    let mut seen: HashMap<String, String> = HashMap::new();
    for actor in &script.actors {
        let identity = voice_identity(script, actor, locked.get(&actor.id).map(|s| s.as_str()));
        if let Some(other) = seen.get(&identity) {
            anyhow::bail!(
                "Roteiro inválido: os atores '{other}' e '{}' compartilham a mesma voz ({identity}).                  Cada personagem deve ter voz própria; troque o voice_preset/wav_path de um deles                  ou defina allow_voice_reuse: true no episódio para permitir o reuso.",
                actor.id
            );
        }
        seen.insert(identity, actor.id.clone());
    }
    Ok(())
}

/// Uma fala com janela de exibição da legenda.
#[derive(Debug, Clone)]
struct SubtitleCue {
    start: f32,
    end: f32,
    text: String,
}

/// Duração estimada da legenda quando não há áudio real para medir.
fn estimate_subtitle_duration(text: &str) -> f32 {
    let chars = text.chars().count() as f32;
    (0.45 + chars * 0.055).clamp(1.2, 4.5)
}

/// Legenda ativa no instante: a fala mais recente cuja janela contém `time`.
fn active_subtitle(cues: &[SubtitleCue], time: f32) -> Option<&str> {
    cues.iter()
        .enumerate()
        .filter(|(_, c)| time >= c.start && time < c.end)
        .max_by(|(ia, a), (ib, b)| {
            a.start
                .partial_cmp(&b.start)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(ia.cmp(ib))
        })
        .map(|(_, c)| c.text.as_str())
}

fn parse_action(name: &str) -> Option<Action> {
    Some(match name {
        "Idle" => Action::Idle,
        "Walk" => Action::Walk,
        "Run" => Action::Run,
        "Jump" => Action::Jump,
        "Punch" => Action::Punch,
        "Kick" => Action::Kick,
        "Dodge" => Action::Dodge,
        "HitReact" => Action::HitReact,
        "PowerUp" => Action::PowerUp,
        "Sit" => Action::Sit,
        "Wave" => Action::Wave,
        "Crouch" => Action::Crouch,
        "Build" => Action::Build,
        "Drive" => Action::Drive,
        "KnockedOut" => Action::KnockedOut,
        "Grab" => Action::Grab,
        "Carry" => Action::Carry,
        "Throw" => Action::Throw,
        "Climb" => Action::Climb,
        "Blast" => Action::Blast,
        "Shield" => Action::Shield,
        _ => return None,
    })
}

fn parse_camera(name: &str) -> Option<CameraMode> {
    Some(match name {
        "Wide" => CameraMode::Wide,
        "CloseUp" => CameraMode::CloseUp,
        "ImpactZoom" => CameraMode::ImpactZoom,
        _ => return None,
    })
}

/// Céu derivado do horário quando o preset oficial não traz cores
/// (o `_100k` de cenários só tem b/t/w/fog/gy).
fn sky_for_time(time_of_day: Option<&str>) -> Option<([u8; 3], [u8; 3])> {
    Some(match time_of_day? {
        "Noite" => ([8, 12, 34], [30, 42, 82]),
        "Eclipse" => ([24, 14, 44], [92, 52, 96]),
        "Alvorada" => ([52, 72, 128], [244, 178, 128]),
        "Manha" => ([70, 130, 200], [196, 226, 244]),
        "Meio-dia" => ([52, 140, 220], [170, 220, 248]),
        "Tarde" => ([64, 110, 180], [238, 196, 150]),
        "PorDoSol" => ([58, 52, 110], [250, 140, 84]),
        "Crepusculo" => ([34, 40, 86], [176, 110, 140]),
        _ => return None,
    })
}

/// Resolve os presets do catálogo antes da simulação, carregando só as
/// categorias usadas. Campo explícito do roteiro vence o preset; o que
/// sobrar vazio recebe o padrão histórico do motor. Erro nomeado em
/// português se categoria/preset não existir.
/// Resultado da resolução de presets: roteiro preenchido, cena, chão e
/// perfil de TTS por ator.
#[derive(Debug)]
struct ResolvedEpisode {
    script: EpisodeScript,
    scene: SceneParams,
    ground_ratio: f32,
    destruction_params: DestructionParams,
    voice_profiles: HashMap<String, TtsVoiceProfile>,
}

fn resolve_presets(script: &EpisodeScript) -> Result<ResolvedEpisode> {
    let mut out = script.clone();
    let catalog_dir = out
        .catalog_dir
        .clone()
        .unwrap_or_else(|| "catalogs".to_string());
    let mut store = CatalogStore::new(&catalog_dir);
    let mut scene = SceneParams::default();
    let mut ground_ratio = 0.80f32;
    let mut locked_voices: HashMap<String, String> = HashMap::new();
    let mut voice_profiles: HashMap<String, TtsVoiceProfile> = HashMap::new();

    if let Some(id) = &out.scenario_preset {
        let value = store
            .get("scenarios", id)
            .with_context(|| format!("Cenário do roteiro não resolvido: preset '{id}'"))?;
        let preset = ScenarioPreset::from_value(&value);
        let sky = match (preset.sky_top, preset.sky_bottom) {
            (Some(t), Some(b)) => Some((t, b)),
            _ => sky_for_time(preset.time_of_day.as_deref()),
        };
        if let Some((top, bottom)) = sky {
            scene.sky_top = Some(Color::rgb(top[0], top[1], top[2]));
            scene.sky_bottom = Some(Color::rgb(bottom[0], bottom[1], bottom[2]));
        }
        scene.ground_color = preset.ground_color.map(|c| Color::rgb(c[0], c[1], c[2]));
        scene.rain_intensity = preset.rain_intensity.unwrap_or(1.0);
        scene.ember_intensity = preset.ember_intensity.unwrap_or(1.0);
        scene.star_intensity = preset.star_intensity.unwrap_or(1.0);
        scene.fog_density = preset.fog_density.unwrap_or(0.0).clamp(0.0, 1.0);
        if let Some(daylight) = preset.daylight {
            scene.daylight = daylight.clamp(0.0, 1.0);
        }
        if let Some(wx) = preset.wind_x {
            scene.wind = Vec2::new(wx.clamp(-1200.0, 1200.0), 0.0);
        }
        if let Some(gy) = preset.ground_y_ratio {
            ground_ratio = gy.clamp(0.55, 0.92);
        }
    }

    // Presets de destruição: buildings (t/h/w) escala e endurece os
    // prédios; destruction_physics (t/f/deb/sh) manda em força,
    // quantidade de escombros e tremor. Sem preset, cidade padrão.
    let mut destruction_params = DestructionParams::default();
    if let Some(id) = &out.building_preset {
        let value = store
            .get("buildings", id)
            .with_context(|| format!("Prédio do roteiro não resolvido: preset '{id}'"))?;
        let h = value.get("h").and_then(|v| v.as_f64()).unwrap_or(30.0) as f32;
        let w = value.get("w").and_then(|v| v.as_f64()).unwrap_or(28.0) as f32;
        destruction_params.building_height_scale = (h / 30.0).clamp(0.6, 1.9);
        destruction_params.building_width_scale = (w / 28.0).clamp(0.6, 1.8);
        destruction_params.toughness = (h / 28.0).clamp(0.7, 1.9);
    }
    if let Some(id) = &out.destruction_preset {
        let value = store.get("destruction_physics", id).with_context(|| {
            format!("Física de destruição do roteiro não resolvida: preset '{id}'")
        })?;
        let f = value.get("f").and_then(|v| v.as_f64()).unwrap_or(115.0) as f32;
        let deb = value.get("deb").and_then(|v| v.as_f64()).unwrap_or(20.0) as f32;
        let sh = value.get("sh").and_then(|v| v.as_f64()).unwrap_or(0.5) as f32;
        destruction_params.force_scale = (f / 115.0).clamp(0.7, 1.6);
        destruction_params.debris_scale = (deb / 20.0).clamp(0.5, 2.2);
        destruction_params.shake_scale = sh.clamp(0.2, 1.5);
    }

    if !out.rain_enabled && out.scenario_preset.is_none() {
        scene.rain_intensity = 0.0;
    }

    for actor in &mut out.actors {
        let mut preset_voice_id: Option<String> = None;
        if let Some(id) = &actor.character_preset {
            let value = store.get("characters", id).with_context(|| {
                format!(
                    "Personagem do ator '{}' não resolvido: preset '{id}'",
                    actor.id
                )
            })?;
            let preset = CharacterPreset::from_value(&value);
            if actor.name.is_none() {
                actor.name = preset.name;
            }
            if actor.style.is_none() {
                actor.style = preset.style.as_deref().and_then(|st| match st {
                    "Cartoon2D" => Some(VisualStyle::Cartoon2D),
                    "AnimeShonen" => Some(VisualStyle::AnimeShonen),
                    _ => None,
                });
            }
            if actor.primary_color.is_none() {
                actor.primary_color = preset.primary_color;
            }
            if actor.secondary_color.is_none() {
                actor.secondary_color = preset.secondary_color;
            }
            if actor.hair_color.is_none() {
                actor.hair_color = preset.hair_color;
            }
            if actor.skin_color.is_none() {
                actor.skin_color = preset.skin_color;
            }
            if actor.aura_color.is_none() {
                actor.aura_color = preset.aura_color;
            }
            if actor.has_cape.is_none() {
                actor.has_cape = preset.has_cape;
            }
            if actor.height_scale.is_none() {
                actor.height_scale = preset.height_scale;
            }
            preset_voice_id = preset.voice_id;
        }
        // Voz: voice_preset explícito, senão a voz travada do personagem.
        // O preset é lido mesmo com DSP explícito, para o perfil de TTS
        // (gênero/rate/pitch por personagem).
        if let Some(locked) = &preset_voice_id {
            locked_voices.insert(actor.id.clone(), locked.clone());
        }
        let voice_id = actor.voice_preset.clone().or(preset_voice_id);
        let mut profile = TtsVoiceProfile {
            voice_name: Some(actor.id.clone()),
            ..Default::default()
        };
        if let Some(id) = &voice_id {
            let value = store.get("voices", id).with_context(|| {
                format!("Voz do ator '{}' não resolvida: preset '{id}'", actor.id)
            })?;
            let preset = VoicePreset::from_value(&value);
            if actor.dsp.is_none() {
                actor.dsp = Some(VoiceDsp {
                    pitch_ratio: preset.dsp.pitch_ratio,
                    drive: preset.dsp.drive,
                    echo_delay_ms: preset.dsp.echo_delay_ms,
                    echo_mix: preset.dsp.echo_mix,
                    gain: preset.dsp.gain,
                });
            }
            profile = TtsVoiceProfile {
                gender: VoiceGender::from_hints(
                    preset.category.as_deref(),
                    preset.edge_voice.as_deref(),
                ),
                voice_name: Some(preset.edge_voice.clone().unwrap_or_else(|| id.clone())),
                rate_pct: preset.rate_pct,
                pitch_hz: preset.pitch_hz,
            };
        }
        if let Some(tts_voice) = &actor.tts_voice {
            profile.voice_name = Some(tts_voice.clone());
        }
        voice_profiles.insert(actor.id.clone(), profile);
        // Padrões históricos para o que continuar vazio.
        if actor.name.is_none() {
            actor.name = Some(actor.id.clone());
        }
        actor.style.get_or_insert(VisualStyle::AnimeShonen);
        actor.has_cape.get_or_insert(false);
        actor.dsp.get_or_insert_with(VoiceDsp::default);
        actor.primary_color.get_or_insert([230, 75, 45]);
        actor.secondary_color.get_or_insert([35, 55, 110]);
        actor.hair_color.get_or_insert([28, 32, 54]);
        actor.skin_color.get_or_insert([245, 206, 178]);
        actor.aura_color.get_or_insert([80, 195, 255]);
        actor.height_scale.get_or_insert(1.0);
    }

    let facing_by_actor: HashMap<String, f32> = out
        .actors
        .iter()
        .map(|a| (a.id.clone(), a.facing))
        .collect();
    for ev in &mut out.events {
        if let Some(id) = &ev.animation_preset {
            let value = store.get("animations", id).with_context(|| {
                format!(
                    "Animação do evento do ator '{}' em {:.2}s não resolvida: preset '{id}'",
                    ev.actor, ev.time
                )
            })?;
            let preset = AnimationPreset::from_value(&value);
            if ev.action.is_none() {
                ev.action = preset.action.as_deref().and_then(parse_action);
            }
            if ev.move_vx.is_none() {
                ev.move_vx = preset.move_vx.or_else(|| {
                    // Oficial sem move_vx: velocidade base x speed_mult,
                    // na direção que o ator encara.
                    let facing = facing_by_actor.get(&ev.actor).copied().unwrap_or(1.0);
                    let sp = preset.speed_mult.unwrap_or(1.0);
                    match ev.action {
                        Some(Action::Walk) => Some(105.0 * sp * facing),
                        Some(Action::Run) => Some(240.0 * sp * facing),
                        _ => None,
                    }
                });
            }
            if ev.camera.is_none() {
                ev.camera = preset.camera.as_deref().and_then(parse_camera);
            }
            if ev.speed_lines.is_none() {
                ev.speed_lines = preset.speed_lines;
            }
            if ev.impact_flash.is_none() {
                ev.impact_flash = preset.impact_flash;
            }
        }
        ev.action.get_or_insert(Action::Idle);
        ev.move_vx.get_or_insert(0.0);
    }

    // Voz única também com a trava resolvida (ex.: voice_preset de um
    // ator igual à voz travada do personagem de outro).
    check_voice_uniqueness(&out, &locked_voices)?;
    // Mundo 3D aprovado pelo Jhonatan: cenário em perspectiva
    // real, personagem anime 2D dentro (rodada 29).
    if out.world_3d {
        scene.world3d = 1.0;
        scene.rain_intensity = 0.0;
        if scene.daylight < 0.8 {
            scene.daylight = 0.85;
        }
    }
    Ok(ResolvedEpisode {
        script: out,
        scene,
        ground_ratio,
        destruction_params,
        voice_profiles,
    })
}

/// Simulação reutilizável de um episódio: atores, eventos, física,
/// combate, câmera, legenda ativa e cena do scenario_preset, com os
/// presets já resolvidos. O render MP4 e o preview da GUI usam a MESMA
/// simulação. `scale` permite simular nas coordenadas do preview
/// (ex.: 0.5 para 640×360 a partir de um roteiro 1280×720).
pub struct EpisodeSimulation {
    script: EpisodeScript,
    scene: SceneParams,
    ground_ratio: f32,
    scale: f32,
    voice_profiles: HashMap<String, TtsVoiceProfile>,
    actors: Vec<CharacterState>,
    rigs: Vec<Option<SpriteRig>>,
    fx: FxSystem,
    world: DestructionWorld,
    sky: SkyWorld,
    cosmos: CosmosWorld,
    house: HouseSite,
    /// Ator executando o ciclo do pedreiro (BuildWallByHand).
    mason_actor: Option<String>,
    vehicle: Vehicle,
    rocket: Rocket,
    physics: PhysicsWorld,
    projectiles: ProjectileWorld,
    environment: EnvironmentWorld,
    ropes: RopeWorld,
    props: PropWorld,
    physics3d: Physics3DWorld,
    /// Acumuladores de emissão contínua (poeira de corrida, brasas
    /// de aura) — taxa por segundo, independente do fps.
    emit_acc: f32,
    destruction_params: DestructionParams,
    cam: Camera,
    events: Vec<ScriptEvent>,
    next_event: usize,
    hitstop_frames: u32,
    /// Ator que a câmera acompanha nos modos CloseUp/ImpactZoom.
    cam_subject: Option<String>,
    frame: usize,
    clock: f32,
    subtitle_cues: Vec<SubtitleCue>,
    lipsync_map: HashMap<String, Vec<(usize, Viseme)>>,
}

impl EpisodeSimulation {
    pub fn new(script: &EpisodeScript) -> Result<Self> {
        Self::new_scaled(script, 1.0)
    }

    pub fn new_scaled(script: &EpisodeScript, scale: f32) -> Result<Self> {
        script.validate()?;
        let resolved = resolve_presets(script)?;
        let script = resolved.script;
        let mut events = script.events.clone();
        events.sort_by(|a, b| {
            a.time
                .partial_cmp(&b.time)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        // Legenda estimada; o render substitui pela duração real da voz.
        let subtitle_cues = script
            .events
            .iter()
            .filter_map(|ev| {
                let text = ev.say.as_deref()?.trim();
                if text.is_empty() {
                    return None;
                }
                Some(SubtitleCue {
                    start: ev.time,
                    end: (ev.time + estimate_subtitle_duration(text)).min(script.duration),
                    text: text.to_string(),
                })
            })
            .collect();
        let rigs: Vec<Option<SpriteRig>> = script
            .actors
            .iter()
            .map(|a| {
                a.sprite_dir
                    .as_deref()
                    .map(|d| SpriteRig::load_dir(Path::new(d)))
            })
            .collect();
        let mut sim = Self {
            script,
            scene: resolved.scene,
            ground_ratio: resolved.ground_ratio,
            scale: if scale.is_finite() && scale > 0.0 {
                scale
            } else {
                1.0
            },
            voice_profiles: resolved.voice_profiles,
            actors: Vec::new(),
            rigs,
            fx: FxSystem::new(2026),
            world: DestructionWorld::new(1.0, 1.0, 1.0, resolved.destruction_params),
            sky: SkyWorld::new(1.0, 1.0),
            cosmos: CosmosWorld::new(1.0, 1.0),
            house: HouseSite::new(1.0, 1.0, 1.0),
            mason_actor: None,
            vehicle: Vehicle::new(1.0, 1.0, 1.0),
            rocket: Rocket::new(1.0, 1.0, 1.0),
            physics: PhysicsWorld::new(1.0, 1.0, 1.0),
            projectiles: ProjectileWorld::new(1.0, 1.0, 1.0),
            environment: EnvironmentWorld::new(1.0, 1.0, 1.0),
            ropes: RopeWorld::new(1.0, 1.0, 1.0),
            props: PropWorld::new(1.0, 1.0, 1.0),
            physics3d: Physics3DWorld::new(),
            emit_acc: 0.0,
            destruction_params: resolved.destruction_params,
            cam: Camera::default(),
            events,
            next_event: 0,
            hitstop_frames: 0,
            cam_subject: None,
            frame: 0,
            clock: 0.0,
            subtitle_cues,
            lipsync_map: HashMap::new(),
        };
        sim.reset();
        Ok(sim)
    }

    fn build_actors(&self) -> Vec<CharacterState> {
        let ground_y = self.ground_y();
        self.script
            .actors
            .iter()
            .map(|a| {
                let skin = a.skin_color.unwrap_or([245, 206, 178]);
                let hair = a.hair_color.unwrap_or([28, 32, 54]);
                let primary = a.primary_color.unwrap_or([230, 75, 45]);
                let secondary = a.secondary_color.unwrap_or([35, 55, 110]);
                let aura = a.aura_color.unwrap_or([80, 195, 255]);
                let cfg = CharacterConfig {
                    id: a.id.clone(),
                    name: a.name.clone().unwrap_or_else(|| a.id.clone()),
                    style: a.style.unwrap_or(VisualStyle::AnimeShonen),
                    skin: Color::rgb(skin[0], skin[1], skin[2]),
                    hair: Color::rgb(hair[0], hair[1], hair[2]),
                    outfit_primary: Color::rgb(primary[0], primary[1], primary[2]),
                    outfit_secondary: Color::rgb(secondary[0], secondary[1], secondary[2]),
                    eye_color: Color::rgb(35, 130, 230),
                    aura_color: Color::rgba(aura[0], aura[1], aura[2], 185),
                    height_scale: a.height_scale.unwrap_or(1.0) * self.scale,
                    has_cape: a.has_cape.unwrap_or(false),
                };
                let depth = a.depth.unwrap_or(0.5).clamp(0.0, 1.0);
                let mut state = CharacterState::new(
                    cfg,
                    Vec2::new(
                        a.x * self.scale,
                        ground_y + (depth - 0.5) * 76.0 * self.scale,
                    ),
                    a.facing,
                    ground_y + (depth - 0.5) * 76.0 * self.scale,
                );
                state.depth = depth;
                state.depth_target = depth;
                state
            })
            .collect()
    }

    /// Volta ao estado inicial (determinístico: mesma sequência de ticks
    /// produz o mesmo estado).
    pub fn reset(&mut self) {
        self.actors = self.build_actors();
        self.fx = FxSystem::new(2026);
        // Cidade reconstruída intacta: seek para trás desfaz a destruição.
        self.world = DestructionWorld::new(
            self.width(),
            self.ground_y(),
            self.scale,
            self.destruction_params,
        );
        // Céu reconstruído inteiro: seek para trás refaz as nuvens.
        self.sky = SkyWorld::new(self.width(), self.height());
        // Cosmos reconstruído: seek para trás desfaz lançamento e Lua quebrada.
        self.cosmos = CosmosWorld::new(self.width(), self.height());
        // Canteiro zerado: seek para trás desfaz a obra e o interior.
        self.house = HouseSite::new(self.width(), self.ground_y(), self.scale);
        self.mason_actor = None;
        // Carro zerado: seek para trás desfaz a direção e o dano.
        self.vehicle = Vehicle::new(self.width(), self.ground_y(), self.scale);
        // Foguete zerado: seek para trás desfaz voo, pouso e dano.
        self.rocket = Rocket::new(self.width(), self.height(), self.scale);
        // Objetos físicos zerados: seek para trás desfaz pilha e quebra.
        self.physics = PhysicsWorld::new(self.width(), self.ground_y(), self.scale);
        // Projéteis/escudos zerados: seek desfaz tiro e reflexão.
        self.projectiles = ProjectileWorld::new(self.width(), self.ground_y(), self.scale);
        // Terreno zerado: seek desfaz lagoa/gelo/lama e o dano.
        self.environment = EnvironmentWorld::new(self.width(), self.ground_y(), self.scale);
        // Cordas/plataformas zeradas: seek desfaz balanço e quebra.
        self.ropes = RopeWorld::new(self.width(), self.ground_y(), self.scale);
        // Objetos de rua zerados: seek desfaz jato, tombo e quebra.
        self.props = PropWorld::new(self.width(), self.ground_y(), self.scale);
        // Física 3D zerada: seek desfaz queda/quique/rolamento.
        // No mundo 3D nasce a cena de corpos caindo em profundidade.
        self.physics3d = Physics3DWorld::new();
        if self.script.world_3d {
            self.physics3d.spawn_demo(self.width());
        }
        self.fx.ground_y = self.ground_y();
        self.emit_acc = 0.0;
        self.cam = Camera::default();
        self.cam.focus = Vec2::new(self.width() * 0.5, self.height() * 0.5);
        self.next_event = 0;
        self.hitstop_frames = 0;
        self.cam_subject = None;
        self.frame = 0;
        self.clock = 0.0;
    }

    pub fn script(&self) -> &EpisodeScript {
        &self.script
    }
    pub fn actors(&self) -> &[CharacterState] {
        &self.actors
    }
    pub fn rigs(&self) -> &[Option<SpriteRig>] {
        &self.rigs
    }
    pub fn camera(&self) -> &Camera {
        &self.cam
    }
    pub fn scene(&self) -> &SceneParams {
        &self.scene
    }
    pub fn fx(&self) -> &FxSystem {
        &self.fx
    }
    /// Cenário destrutível vivo (prédios/props/escombros/crateras).
    pub fn destruction(&self) -> &DestructionWorld {
        &self.world
    }
    /// Céu vivo (nuvens destrutíveis, sol/lua, fator de chuva).
    pub fn sky(&self) -> &SkyWorld {
        &self.sky
    }
    /// Mundo cósmico vivo (altitude, Lua, fragmentos, asteroides).
    pub fn cosmos(&self) -> &CosmosWorld {
        &self.cosmos
    }
    /// Casa em construção/pronta (obra, interior, integridade).
    pub fn house(&self) -> &HouseSite {
        &self.house
    }
    /// Carro vivo (física, ocupantes, dano).
    pub fn vehicle(&self) -> &Vehicle {
        &self.vehicle
    }
    /// Foguete vivo (propulsão, ocupantes, dano, pedaços).
    pub fn rocket(&self) -> &Rocket {
        &self.rocket
    }
    /// Objetos físicos vivos (corpos rígidos P1/P5).
    pub fn physics(&self) -> &PhysicsWorld {
        &self.physics
    }
    /// Projéteis e escudos vivos (P6).
    pub fn projectiles(&self) -> &ProjectileWorld {
        &self.projectiles
    }
    /// Terreno vivo (água/gelo/lama, P7/P8).
    pub fn environment(&self) -> &EnvironmentWorld {
        &self.environment
    }
    /// Cordas/correntes/plataformas vivas (P9/P8).
    pub fn ropes(&self) -> &RopeWorld {
        &self.ropes
    }
    /// Objetos de rua vivos (P5).
    pub fn props(&self) -> &PropWorld {
        &self.props
    }
    pub fn time(&self) -> f32 {
        self.clock
    }
    pub fn duration(&self) -> f32 {
        self.script.duration
    }
    pub fn fps(&self) -> u32 {
        self.script.fps.max(12)
    }
    pub fn width(&self) -> f32 {
        self.script.width as f32 * self.scale
    }
    pub fn height(&self) -> f32 {
        self.script.height as f32 * self.scale
    }
    pub fn ground_y(&self) -> f32 {
        self.script.height as f32 * self.ground_ratio * self.scale
    }
    pub fn total_frames(&self) -> usize {
        (self.script.duration * self.fps() as f32).ceil() as usize
    }
    pub fn subtitle(&self) -> Option<&str> {
        active_subtitle(&self.subtitle_cues, self.clock)
    }
    pub fn voice_profiles(&self) -> &HashMap<String, TtsVoiceProfile> {
        &self.voice_profiles
    }

    /// Substitui legenda/lip-sync estimados pelos medidos do áudio real.
    fn set_audio_cues(
        &mut self,
        cues: Vec<SubtitleCue>,
        lipsync: HashMap<String, Vec<(usize, Viseme)>>,
    ) {
        self.subtitle_cues = cues;
        self.lipsync_map = lipsync;
    }

    /// Avança um frame: aplica eventos do instante, física com
    /// sub-stepping, combate, colisões e câmera.
    pub fn tick_frame(&mut self) {
        if self.frame >= self.total_frames() {
            return;
        }
        let fps = self.fps();
        let frame_dt = 1.0 / fps as f32;
        let sub_dt = frame_dt / PHYSICS_SUBSTEPS as f32;
        let time = self.frame as f32 * frame_dt;
        let scale = self.scale;
        let width = self.width();

        while self.next_event < self.events.len() && self.events[self.next_event].time <= time {
            let ev = self.events[self.next_event].clone();
            let ev_action = ev.action.unwrap_or(Action::Idle);
            let ev_move_vx = ev.move_vx.unwrap_or(0.0) * scale;
            if let Some(a) = self.actors.iter_mut().find(|a| a.config.id == ev.actor) {
                // Saúde antes da ação: Revive levanta e a ação do
                // mesmo evento já vale; Damage derruba em KO e a
                // ação é ignorada pelo rig (estado travado).
                if let Some(h) = ev.health {
                    match h.kind {
                        HealthKind::Damage => {
                            let dir = if a.facing >= 0.0 { -1.0 } else { 1.0 };
                            a.apply_damage(
                                h.amount,
                                Vec2::new(dir * 260.0 * scale, -180.0 * scale),
                            );
                        }
                        HealthKind::Heal => {
                            a.heal(h.amount);
                        }
                        HealthKind::Revive => {
                            a.revive(h.amount);
                        }
                    }
                }
                if let Some(depth) = ev.depth {
                    a.set_depth_target(depth);
                }
                if ev_action == Action::Climb {
                    if let Some(vy) = ev.move_vy {
                        a.climb_vy = vy * scale;
                    }
                }
                a.set_action(ev_action);
                let target_vx = if ev_move_vx != 0.0 {
                    ev_move_vx
                } else if ev_action == Action::Run {
                    240.0 * scale * a.facing
                } else if ev_action == Action::Walk {
                    105.0 * scale * a.facing
                } else {
                    0.0
                };
                // Terreno (P7/P8): o roteiro pede a velocidade, o
                // chão decide — no gelo o corpo mantém o embalo e
                // acelera/freia deslizando; fora dele, chega já.
                a.desired_vx = target_vx;
                if a.terrain_traction > 0.45 || !a.grounded {
                    a.vel.x = target_vx;
                }
                if ev_action == Action::Run || ev_action == Action::Jump {
                    let pos = a.pos;
                    self.fx.spawn_dust(pos, 8);
                }
            }
            if let Some(mode) = ev.camera {
                self.cam.mode = mode;
                self.cam_subject = Some(ev.actor.clone());
                self.cam.target_zoom = match mode {
                    CameraMode::Wide => 1.0,
                    CameraMode::CloseUp => 1.65,
                    CameraMode::ImpactZoom => 1.95,
                };
            }
            if let Some(orbit) = ev.camera_orbit {
                self.cam.target_orbit = orbit.clamp(-1.0, 1.0);
            }
            if let Some(sl) = ev.speed_lines {
                self.cam.speed_lines = self.cam.speed_lines.max(sl);
            }
            if let Some(fl) = ev.impact_flash {
                self.cam.impact_flash = self.cam.impact_flash.max(fl);
                self.cam.add_trauma(1.0);
                self.hitstop_frames = 2;
            }
            if let Some(d) = ev.destruction {
                let actor_pos = self
                    .actors
                    .iter()
                    .find(|a| a.config.id == ev.actor)
                    .map(|a| a.pos)
                    .unwrap_or(Vec2::new(width * 0.5, self.ground_y()));
                let center = Vec2::new(
                    d.x.map(|v| v * scale).unwrap_or(actor_pos.x),
                    d.y.map(|v| v * scale).unwrap_or(actor_pos.y - 70.0 * scale),
                );
                // Explosão no espaço (meteoro raspando no foguete)
                // não fere a cidade/carro/casa lá embaixo na rua.
                let in_space = self.cosmos.altitude > 0.35;
                let report = if in_space {
                    Default::default()
                } else {
                    match d.kind {
                        DestructionKind::Blast => {
                            self.world.apply_blast(center, d.radius * scale, d.force)
                        }
                        DestructionKind::Explosion => {
                            self.cam.impact_flash = self.cam.impact_flash.max(0.75);
                            self.world
                                .apply_blast(center, d.radius * scale, d.force * 1.35)
                        }
                        DestructionKind::Collapse => self.world.collapse_nearest(center.x),
                    }
                };
                // Explosão também fere quem está perto (item 12):
                // dano e empurrão radiais com falloff pelo raio;
                // Collapse é desabamento, não onda de choque.
                if d.kind != DestructionKind::Collapse {
                    for a in &mut self.actors {
                        let body = a.pos + Vec2::new(0.0, -80.0 * scale);
                        let delta = body - center;
                        let dist = delta.length();
                        let reach = d.radius * scale;
                        if dist < reach && !a.is_ko() {
                            let falloff = 1.0 - dist / reach;
                            let amount = (d.force * 16.0 * falloff * falloff).min(45.0);
                            if amount > 1.0 {
                                let dir = if dist > 1.0 {
                                    delta * (1.0 / dist)
                                } else {
                                    Vec2::new(0.0, -1.0)
                                };
                                a.apply_damage(
                                    amount,
                                    dir * 420.0 * scale + Vec2::new(0.0, -160.0 * scale),
                                );
                            }
                        }
                    }
                }
                // A casa construída também é física: explosão quebra
                // tijolos/telhas dela junto com o resto da cidade.
                let house_report = if in_space {
                    Default::default()
                } else {
                    self.house.apply_blast(center, d.radius * scale, d.force)
                };
                let vehicle_report = if in_space {
                    Default::default()
                } else {
                    self.vehicle.apply_blast(center, d.radius * scale, d.force)
                };
                // Objetos físicos voam/quebram com a onda; barril
                // que explode gera onda secundária em cadeia.
                if !in_space && d.kind != DestructionKind::Collapse {
                    let mut phys = self.physics.apply_blast(center, d.radius * scale, d.force);
                    let mut chain = 0;
                    while !phys.exploded.is_empty() && chain < 4 {
                        chain += 1;
                        let spots = std::mem::take(&mut phys.exploded);
                        for spot in spots {
                            self.fx.spawn_explosion(spot, 2.4);
                            self.cam.add_trauma(0.55);
                            let secondary = self.physics.apply_blast(spot, 340.0 * scale, 3.4);
                            phys.exploded.extend(secondary.exploded);
                        }
                    }
                    if phys.broken > 0 {
                        self.fx.spawn_dust(center, 12);
                    }
                }
                // Explosão também bate no terreno: gelo quebra,
                // água espirra e baixa, lama espirra (P7/P8).
                if !in_space && center.y > self.ground_y() - 190.0 * scale {
                    let terrain = self.environment.damage_at(center.x, d.force);
                    if terrain.broken {
                        self.cam.add_trauma(0.4);
                        self.fx.spawn_dust(center, 12);
                    }
                }
                // Explosão balança/rompe cordas e quebra plataforma.
                if !in_space && d.kind != DestructionKind::Collapse {
                    let rope_report = self.ropes.apply_blast(center, d.radius * scale, d.force);
                    if rope_report.rope_cut || rope_report.platform_broken {
                        self.cam.add_trauma(0.5);
                        self.fx.spawn_dust(center, 12);
                    }
                }
                // Explosão derruba hidrante/poste/árvore e cia.
                if !in_space && d.kind != DestructionKind::Collapse {
                    let prop_report = self.props.apply_blast(center, d.radius * scale, d.force);
                    if prop_report.broken_now {
                        self.cam.add_trauma(0.5);
                        if let Some(pos) = prop_report.pos {
                            self.fx.spawn_dust(pos, 14);
                        }
                    }
                }
                let rocket_report = self.rocket.apply_blast(center, d.radius * scale, d.force);
                if rocket_report.any() {
                    let rc = self.rocket.center();
                    self.fx
                        .spawn_sparks(rc, Color::rgba(255, 205, 110, 255), 16, 0.0);
                    self.cam.add_trauma(if rocket_report.destroyed_now {
                        0.9
                    } else {
                        0.45
                    });
                    if rocket_report.destroyed_now {
                        self.fx.spawn_explosion(rc, d.force * 1.3);
                        self.cam.impact_flash = self.cam.impact_flash.max(0.85);
                    }
                }
                if vehicle_report.any() {
                    self.fx.spawn_sparks(
                        self.vehicle.center(),
                        Color::rgba(255, 200, 110, 255),
                        14,
                        0.0,
                    );
                    if vehicle_report.launched {
                        self.cam.add_trauma(0.5);
                    }
                }
                if house_report.any() {
                    self.fx.spawn_dust(
                        center,
                        (8.0 + house_report.damage * 2.0).clamp(8.0, 36.0) as usize,
                    );
                }
                if report.any() || house_report.any() || rocket_report.any() {
                    self.fx.spawn_explosion(center, d.force);
                    // Explosão alta também rasga as nuvens no caminho
                    // (no espaço não há nuvem para rasgar).
                    let sky_report = if in_space {
                        Default::default()
                    } else {
                        self.sky.dissipate(center, d.radius * scale, d.force * 0.7)
                    };
                    if let Some(pos) = sky_report.hit_pos {
                        self.fx.spawn_vapor(pos, 14);
                    }
                    if sky_report.lightning {
                        self.cam.impact_flash = self.cam.impact_flash.max(0.9);
                        self.cam.add_trauma(0.55);
                    }
                    self.fx.spawn_dust(
                        Vec2::new(center.x, self.ground_y()),
                        (10.0 + report.damage * 4.0).clamp(10.0, 42.0) as usize,
                    );
                    let trauma = report.trauma() * self.destruction_params.shake_scale;
                    self.cam.add_trauma(trauma.clamp(0.0, 1.0));
                    if report.buildings_collapsed > 0 {
                        self.hitstop_frames = self.hitstop_frames.max(3);
                    }
                }
            }
            if let Some(sk) = ev.sky {
                let actor_pos = self
                    .actors
                    .iter()
                    .find(|a| a.config.id == ev.actor)
                    .map(|a| a.pos)
                    .unwrap_or(Vec2::new(width * 0.5, self.ground_y()));
                // Sem x/y: mira a nuvem viva mais perto do ator.
                let target = match (sk.x, sk.y) {
                    (Some(x), Some(y)) => Vec2::new(x * scale, y * scale),
                    _ => self
                        .sky
                        .nearest_cloud(actor_pos.x)
                        .unwrap_or(Vec2::new(actor_pos.x, self.height() * 0.25)),
                };
                match sk.kind {
                    SkyKind::DissipateCloud => {
                        let report = self.sky.dissipate(target, sk.radius * scale, sk.force);
                        if let Some(pos) = report.hit_pos {
                            self.fx
                                .spawn_vapor(pos, (16.0 + report.damage * 22.0) as usize);
                            self.fx.spawn_sparks(
                                pos,
                                Color::rgba(190, 225, 255, 255),
                                (10.0 * sk.force) as usize,
                                0.0,
                            );
                        }
                        if report.lightning {
                            self.cam.impact_flash = self.cam.impact_flash.max(0.92);
                            self.cam.add_trauma(0.6);
                            self.hitstop_frames = self.hitstop_frames.max(2);
                        }
                        if report.dissipated {
                            self.cam.add_trauma(0.35);
                        }
                    }
                    SkyKind::Lightning => {
                        self.cam.impact_flash = self.cam.impact_flash.max(0.95);
                        self.cam.add_trauma(0.65);
                        self.hitstop_frames = self.hitstop_frames.max(2);
                        self.fx
                            .spawn_sparks(target, Color::rgba(200, 230, 255, 255), 26, 0.0);
                        // O raio também fere a nuvem que o soltou.
                        let report =
                            self.sky
                                .dissipate(target, sk.radius * scale * 0.6, sk.force * 0.5);
                        if let Some(pos) = report.hit_pos {
                            self.fx.spawn_vapor(pos, 10);
                        }
                    }
                }
            }
            if let Some(cs) = ev.cosmos {
                match cs.kind {
                    CosmosKind::LaunchToSpace => {
                        self.cosmos.launch(cs.force);
                        // Impulso de lançamento: todo mundo sai do
                        // chão junto com a câmera que sobe.
                        for a in &mut self.actors {
                            a.grounded = false;
                            a.vel.y = a.vel.y.min(-430.0 * scale);
                            let pos = a.pos;
                            self.fx.spawn_dust(pos, 14);
                            self.fx.spawn_sparks(pos, a.config.aura_color, 10, 0.0);
                        }
                        self.cam.add_trauma(0.45);
                        self.cam.speed_lines = self.cam.speed_lines.max(0.85);
                    }
                    CosmosKind::DestroyMoon => {
                        let report = self.cosmos.strike_moon(cs.force);
                        if report.any() {
                            let mp = self.cosmos.moon_pos();
                            self.fx.spawn_explosion(mp, cs.force);
                            self.fx.spawn_sparks(
                                mp,
                                Color::rgba(220, 232, 255, 255),
                                (18.0 * cs.force) as usize,
                                0.0,
                            );
                            self.cam.impact_flash = self
                                .cam
                                .impact_flash
                                .max(if report.moon_broken { 0.95 } else { 0.7 });
                            self.cam
                                .add_trauma(if report.moon_broken { 1.0 } else { 0.6 });
                            if report.moon_broken {
                                self.hitstop_frames = self.hitstop_frames.max(3);
                            }
                        }
                    }
                    CosmosKind::DestroySun | CosmosKind::Supernova => {
                        let force = if cs.kind == CosmosKind::Supernova {
                            cs.force.max(3.4)
                        } else {
                            cs.force
                        };
                        let report = self.cosmos.strike_sun(force);
                        if report.any() {
                            let sp = self.cosmos.sun_pos();
                            self.fx.spawn_explosion(sp, force * 1.2);
                            self.fx.spawn_sparks(
                                sp,
                                Color::rgba(255, 205, 110, 255),
                                (26.0 * force) as usize,
                                0.0,
                            );
                            self.cam.impact_flash = self
                                .cam
                                .impact_flash
                                .max(if report.supernova { 1.0 } else { 0.75 });
                            self.cam
                                .add_trauma(if report.supernova { 1.0 } else { 0.65 });
                            if report.supernova {
                                self.hitstop_frames = self.hitstop_frames.max(4);
                                self.cam.speed_lines = self.cam.speed_lines.max(0.9);
                                // Onda de calor empurra todo mundo
                                // para longe do Sol (massa do ator
                                // já está no vel; longe = menos).
                                for a in &mut self.actors {
                                    let dir = a.pos - sp;
                                    let d = dir.length().max(60.0);
                                    let push = (380.0 * (1.0 - d / 2200.0)).clamp(70.0, 380.0);
                                    a.vel += dir.normalized() * push * scale;
                                    a.grounded = false;
                                }
                            }
                        }
                    }
                    CosmosKind::ReigniteSun => {
                        let report = self.cosmos.reignite_sun(cs.force);
                        if report.any() {
                            let sp = self.cosmos.sun_pos();
                            self.fx.spawn_sparks(
                                sp,
                                Color::rgba(255, 224, 150, 255),
                                (22.0 * cs.force) as usize,
                                0.0,
                            );
                            self.fx
                                .spawn_aura_motes(sp, Color::rgba(255, 190, 90, 255), 16);
                        }
                    }
                    CosmosKind::MeteorShower => {
                        let report = self.cosmos.meteor_shower(cs.force);
                        if report.any() {
                            self.cam.speed_lines = self.cam.speed_lines.max(0.6);
                        }
                    }
                    CosmosKind::ReturnToEarth => {
                        self.cosmos.return_to_earth(cs.force);
                    }
                }
            }
            if let Some(ph) = ev.physics {
                let (actor_idx, actor_pos, actor_facing, actor_vel) = self
                    .actors
                    .iter()
                    .enumerate()
                    .find(|(_, a)| a.config.id == ev.actor)
                    .map(|(i, a)| (i, a.pos, a.facing, a.vel))
                    .unwrap_or((
                        usize::MAX,
                        Vec2::new(width * 0.5, self.ground_y()),
                        1.0,
                        Vec2::ZERO,
                    ));
                let x =
                    ph.x.map(|v| v * scale)
                        .unwrap_or(actor_pos.x + actor_facing * 150.0 * scale);
                match ph.kind {
                    PhysicsKind::SpawnCrate
                    | PhysicsKind::SpawnBarrel
                    | PhysicsKind::SpawnBall
                    | PhysicsKind::SpawnPlank => {
                        let kind = match ph.kind {
                            PhysicsKind::SpawnCrate => BodyKind::Crate,
                            PhysicsKind::SpawnBarrel => BodyKind::Barrel,
                            PhysicsKind::SpawnBall => BodyKind::Ball,
                            _ => BodyKind::Plank,
                        };
                        let half_h = match kind {
                            BodyKind::Barrel => 40.0,
                            BodyKind::Ball => 26.0,
                            BodyKind::Plank => 9.0,
                            BodyKind::Crate => 34.0,
                        } * scale;
                        let y = ph.y.map(|v| v * scale).unwrap_or(self.ground_y() - half_h);
                        self.physics.spawn(
                            kind,
                            Vec2::new(x, y),
                            Vec2::new(ph.vx * scale, ph.vy * scale),
                        );
                        self.fx.spawn_dust(Vec2::new(x, self.ground_y()), 6);
                    }
                    PhysicsKind::SpawnStack => {
                        self.physics.spawn_stack(x, ph.count);
                        self.fx.spawn_dust(Vec2::new(x, self.ground_y()), 14);
                        self.cam.add_trauma(0.15);
                    }
                    PhysicsKind::Impulse => {
                        let center = Vec2::new(
                            x,
                            ph.y.map(|v| v * scale)
                                .unwrap_or(actor_pos.y - 60.0 * scale),
                        );
                        let mut phys =
                            self.physics
                                .apply_blast(center, ph.radius * scale, ph.force);
                        let mut chain = 0;
                        while !phys.exploded.is_empty() && chain < 4 {
                            chain += 1;
                            let spots = std::mem::take(&mut phys.exploded);
                            for spot in spots {
                                self.fx.spawn_explosion(spot, 2.4);
                                self.cam.add_trauma(0.55);
                                let secondary = self.physics.apply_blast(spot, 340.0 * scale, 3.4);
                                phys.exploded.extend(secondary.exploded);
                            }
                        }
                        self.fx.spawn_dust(center, 10);
                    }
                    PhysicsKind::Clear => self.physics.clear(),
                    PhysicsKind::Grab => {
                        // Alcance das mãos: centro à frente do
                        // peito (ou ponto x/y do roteiro), raio
                        // generoso mas finito — longe não agarra.
                        let reach_center = match (ph.x, ph.y) {
                            (Some(gx), Some(gy)) => Vec2::new(gx * scale, gy * scale),
                            _ => actor_pos + Vec2::new(actor_facing * 55.0 * scale, -70.0 * scale),
                        };
                        if actor_idx != usize::MAX
                            && self
                                .physics
                                .grab_nearest(actor_idx as u32, reach_center, 165.0 * scale)
                                .is_some()
                        {
                            self.fx.spawn_dust(actor_pos, 5);
                        }
                    }
                    PhysicsKind::Throw => {
                        if actor_idx != usize::MAX {
                            if let Some(held) = self.physics.held_index(actor_idx as u32) {
                                let mass = self.physics.bodies[held].mass;
                                let dir = if ph.vx.abs() > 0.01 || ph.vy.abs() > 0.01 {
                                    Vec2::new(ph.vx, ph.vy)
                                } else {
                                    Vec2::new(actor_facing * 0.82, -0.57)
                                };
                                let vel =
                                    actor_vel * 0.45 + throw_velocity(mass, ph.force, dir) * scale;
                                let spin = actor_facing * (2.0 + ph.force) * (10.0 / (mass + 4.0));
                                self.physics.release_held(actor_idx as u32, vel, spin);
                                self.fx.spawn_dust(actor_pos, 7);
                                self.cam.speed_lines = self.cam.speed_lines.max(0.45);
                            }
                        }
                    }
                    PhysicsKind::Drop => {
                        if actor_idx != usize::MAX {
                            let vel =
                                actor_vel * 0.35 + Vec2::new(actor_facing * 26.0 * scale, 0.0);
                            if self
                                .physics
                                .release_held(actor_idx as u32, vel, actor_facing * 0.7)
                                .is_some()
                            {
                                self.fx.spawn_dust(actor_pos, 4);
                            }
                        }
                    }
                }
            }
            if let Some(pj) = ev.projectile {
                // Projéteis/escudo (P6): esfera sai das mãos na
                // cor da aura do ator; escudo é a bolha dele.
                if let Some((idx, a)) = self
                    .actors
                    .iter()
                    .enumerate()
                    .find(|(_, a)| a.config.id == ev.actor)
                {
                    let color = a.config.aura_color.with_alpha(255);
                    let hands = a.pos + Vec2::new(a.facing * 78.0 * scale, -104.0 * scale);
                    let vel = if pj.vx.abs() > 0.01 || pj.vy.abs() > 0.01 {
                        Vec2::new(pj.vx * scale, pj.vy * scale)
                    } else {
                        Vec2::new(a.facing * 790.0 * scale, -155.0 * scale)
                    };
                    match pj.kind {
                        ProjectileKind::Fire => {
                            if self
                                .projectiles
                                .fire(idx as u32, hands, vel, pj.force, color)
                            {
                                self.fx.spawn_sparks(hands, color, 12, a.facing);
                                self.cam.speed_lines = self.cam.speed_lines.max(0.35);
                            }
                        }
                        ProjectileKind::Volley => {
                            let fired = self
                                .projectiles
                                .volley(idx as u32, hands, vel, pj.force, pj.count, color);
                            if fired > 0 {
                                self.fx.spawn_sparks(hands, color, 16, a.facing);
                                self.cam.speed_lines = self.cam.speed_lines.max(0.5);
                            }
                        }
                        ProjectileKind::Shield => {
                            self.projectiles.shield_on(idx as u32, color);
                            let center = a.pos + Vec2::new(0.0, -95.0 * scale);
                            self.fx.spawn_aura_motes(center, color, 14);
                        }
                        ProjectileKind::DropShield => {
                            self.projectiles.shield_off(idx as u32);
                        }
                    }
                }
            }
            if let Some(en) = ev.environment {
                let actor_pos = self
                    .actors
                    .iter()
                    .find(|a| a.config.id == ev.actor)
                    .map(|a| a.pos)
                    .unwrap_or(Vec2::new(width * 0.5, self.ground_y()));
                match en.kind {
                    EnvironmentKind::Clear => self.environment.clear(),
                    kind => {
                        let x = en.x.map(|v| v * scale).unwrap_or(actor_pos.x);
                        if kind == EnvironmentKind::Bridge {
                            self.environment
                                .spawn_bridge(x, en.width * scale, en.depth * scale);
                        } else if kind == EnvironmentKind::River {
                            self.environment.spawn_river(
                                x,
                                en.width * scale,
                                en.depth * scale,
                                en.flow,
                            );
                        } else if kind == EnvironmentKind::Waterfall {
                            self.environment.spawn_waterfall(
                                x,
                                en.width * scale,
                                en.depth * scale,
                                en.flow,
                            );
                        } else {
                            let terrain = match kind {
                                EnvironmentKind::Water => TerrainKind::Water,
                                EnvironmentKind::Ice => TerrainKind::Ice,
                                _ => TerrainKind::Mud,
                            };
                            self.environment
                                .spawn(terrain, x, en.width * scale, en.depth * scale);
                        }
                        self.cam.add_trauma(0.12);
                    }
                }
            }
            if let Some(rp) = ev.rope {
                let actor_pos = self
                    .actors
                    .iter()
                    .find(|a| a.config.id == ev.actor)
                    .map(|a| a.pos)
                    .unwrap_or(Vec2::new(width * 0.5, self.ground_y()));
                let x = rp.x.map(|v| v * scale).unwrap_or(actor_pos.x);
                match rp.kind {
                    RopeEventKind::SpawnRope | RopeEventKind::SpawnChain => {
                        let kind = if rp.kind == RopeEventKind::SpawnChain {
                            RopeKind::Chain
                        } else {
                            RopeKind::Rope
                        };
                        let anchor = Vec2::new(
                            x,
                            rp.y.map(|v| v * scale)
                                .unwrap_or(self.ground_y() - 470.0 * scale),
                        );
                        self.ropes.spawn_rope(
                            kind,
                            anchor,
                            rp.length * scale,
                            (rp.force.abs() * 10.0).clamp(2.0, 80.0),
                        );
                        self.fx.spawn_dust(anchor, 5);
                    }
                    RopeEventKind::SpawnPlatform => {
                        let center = Vec2::new(
                            x,
                            rp.y.map(|v| v * scale)
                                .unwrap_or(self.ground_y() - 190.0 * scale),
                        );
                        self.ropes.spawn_platform(
                            center,
                            rp.length * scale,
                            rp.range * scale,
                            rp.speed * scale,
                            rp.vertical,
                        );
                        self.fx.spawn_dust(center, 8);
                        self.cam.add_trauma(0.12);
                    }
                    RopeEventKind::Swing => {
                        let near = Vec2::new(x, rp.y.map(|v| v * scale).unwrap_or(actor_pos.y));
                        if self.ropes.swing_nearest(near, rp.force) {
                            self.cam.speed_lines = self.cam.speed_lines.max(0.3);
                        }
                    }
                    RopeEventKind::Cut => {
                        let near = Vec2::new(x, rp.y.map(|v| v * scale).unwrap_or(actor_pos.y));
                        let report = self.ropes.cut_nearest(near);
                        if report.rope_cut {
                            self.cam.add_trauma(0.4);
                            if let Some(pos) = report.pos {
                                self.fx.spawn_dust(pos, 10);
                            }
                        }
                    }
                    RopeEventKind::BreakPlatform => {
                        let near = Vec2::new(x, rp.y.map(|v| v * scale).unwrap_or(actor_pos.y));
                        let report = self.ropes.break_platform_nearest(near);
                        if report.platform_broken {
                            self.cam.add_trauma(0.5);
                            if let Some(pos) = report.pos {
                                self.fx.spawn_dust(pos, 14);
                            }
                        }
                    }
                    RopeEventKind::Clear => self.ropes.clear(),
                }
            }
            if let Some(pr) = ev.prop {
                let actor_pos = self
                    .actors
                    .iter()
                    .find(|a| a.config.id == ev.actor)
                    .map(|a| a.pos)
                    .unwrap_or(Vec2::new(width * 0.5, self.ground_y()));
                let x = pr.x.map(|v| v * scale).unwrap_or(actor_pos.x);
                match pr.kind {
                    PropEventKind::Clear => self.props.clear(),
                    PropEventKind::Toggle => {
                        let report = self.props.toggle_nearest(Vec2::new(x, actor_pos.y));
                        if let Some(pos) = report.pos {
                            self.fx.spawn_dust(pos, 5);
                        }
                    }
                    kind => {
                        let object = match kind {
                            PropEventKind::SpawnHydrant => StreetObjectKind::Hydrant,
                            PropEventKind::SpawnTrafficLight => StreetObjectKind::TrafficLight,
                            PropEventKind::SpawnStreetLamp => StreetObjectKind::StreetLamp,
                            PropEventKind::SpawnSign => StreetObjectKind::Sign,
                            PropEventKind::SpawnTrashCan => StreetObjectKind::TrashCan,
                            _ => StreetObjectKind::Tree,
                        };
                        self.props.spawn(object, x, pr.dir);
                        self.fx.spawn_dust(Vec2::new(x, self.ground_y()), 7);
                    }
                }
            }
            if let Some(ct) = ev.construction {
                let actor_pos = self
                    .actors
                    .iter()
                    .find(|a| a.config.id == ev.actor)
                    .map(|a| a.pos)
                    .unwrap_or(Vec2::new(width * 0.5, self.ground_y()));
                match ct.kind {
                    ConstructionKind::BuildHouse => {
                        let center_x = ct.x.map(|v| v * scale).unwrap_or(actor_pos.x);
                        self.house.start_build(center_x, ct.seconds);
                        self.fx.spawn_dust(Vec2::new(center_x, self.ground_y()), 18);
                        self.cam.add_trauma(0.18);
                    }
                    ConstructionKind::BuildWallByHand => {
                        let center_x =
                            ct.x.map(|v| v * scale)
                                .unwrap_or(actor_pos.x + 180.0 * scale);
                        self.house
                            .start_manual_wall_rows(center_x, ct.seconds, ct.rows);
                        self.mason_actor = Some(ev.actor.clone());
                        self.fx.spawn_dust(Vec2::new(center_x, self.ground_y()), 10);
                    }
                    ConstructionKind::EnterHouse => {
                        self.house.enter();
                    }
                    ConstructionKind::ExitHouse => {
                        self.house.exit();
                    }
                }
            }
            if let Some(vh) = ev.vehicle {
                let actor_pos = self
                    .actors
                    .iter()
                    .find(|a| a.config.id == ev.actor)
                    .map(|a| a.pos)
                    .unwrap_or(Vec2::new(width * 0.5, self.ground_y()));
                match vh.kind {
                    VehicleKind::SpawnCar => {
                        let x = vh.x.map(|v| v * scale).unwrap_or(actor_pos.x);
                        self.vehicle.spawn(x);
                        self.fx.spawn_dust(Vec2::new(x, self.ground_y()), 10);
                    }
                    VehicleKind::EnterCar => {
                        if self.vehicle.active {
                            self.vehicle.door_target = 1.0;
                            if self.vehicle.driver.is_none() {
                                self.vehicle.driver = Some(ev.actor.clone());
                            } else if self.vehicle.passenger.is_none()
                                && self.vehicle.driver.as_deref() != Some(ev.actor.as_str())
                            {
                                self.vehicle.passenger = Some(ev.actor.clone());
                            }
                        }
                    }
                    VehicleKind::Drive => {
                        self.vehicle.throttle = vh.throttle;
                        self.vehicle.braking = false;
                        self.vehicle.door_target = 0.0;
                    }
                    VehicleKind::Brake => {
                        self.vehicle.throttle = 0.0;
                        self.vehicle.braking = true;
                    }
                    VehicleKind::Honk => {
                        self.vehicle.honk_t = 0.6;
                    }
                    VehicleKind::ExitCar => {
                        self.vehicle.door_target = 1.0;
                        if self.vehicle.driver.as_deref() == Some(ev.actor.as_str()) {
                            self.vehicle.driver = None;
                            self.vehicle.throttle = 0.0;
                        }
                        if self.vehicle.passenger.as_deref() == Some(ev.actor.as_str()) {
                            self.vehicle.passenger = None;
                        }
                        let exit_pos = Vec2::new(
                            (self.vehicle.x + 215.0 * scale * self.vehicle.facing)
                                .clamp(42.0 * scale, width - 42.0 * scale),
                            self.ground_y(),
                        );
                        if let Some(a) = self.actors.iter_mut().find(|a| a.config.id == ev.actor) {
                            a.pos = exit_pos;
                            a.vel = Vec2::ZERO;
                            a.grounded = true;
                        }
                    }
                }
            }
            if let Some(rk) = ev.rocket {
                let actor_pos = self
                    .actors
                    .iter()
                    .find(|a| a.config.id == ev.actor)
                    .map(|a| a.pos)
                    .unwrap_or(Vec2::new(width * 0.5, self.ground_y()));
                match rk.kind {
                    RocketKind::SpawnRocket => {
                        let x = rk.x.map(|v| v * scale).unwrap_or(actor_pos.x);
                        self.rocket.spawn(x, self.ground_y());
                        self.fx.spawn_dust(Vec2::new(x, self.ground_y()), 12);
                    }
                    RocketKind::EnterRocket => {
                        if self.rocket.active && !self.rocket.destroyed {
                            self.rocket.door_target = 1.0;
                            if self.rocket.pilot.is_none() {
                                self.rocket.pilot = Some(ev.actor.clone());
                            } else if self.rocket.passenger.is_none()
                                && self.rocket.pilot.as_deref() != Some(ev.actor.as_str())
                            {
                                self.rocket.passenger = Some(ev.actor.clone());
                            }
                        }
                    }
                    RocketKind::Ignite => {
                        // Decolando da Lua: ela recua para o céu.
                        if self.rocket.landed_on == LandedOn::Moon {
                            self.cosmos.moon_approach_target = 0.0;
                        }
                        self.rocket.ignite(rk.throttle);
                        let base = self.rocket.pos;
                        self.fx.spawn_smoke(base, 16, false);
                        self.fx.spawn_dust(base, 18);
                        self.cam.add_trauma(0.45);
                        self.cam.speed_lines = self.cam.speed_lines.max(0.65);
                    }
                    RocketKind::Thrust => {
                        self.rocket.thrust(rk.throttle, rk.tilt);
                    }
                    RocketKind::Maneuver => {
                        self.rocket.maneuver(rk.force, rk.tilt);
                        let nozzle = self.rocket.nozzle_pos();
                        self.fx.spawn_sparks(
                            nozzle,
                            Color::rgba(170, 220, 255, 255),
                            10,
                            rk.tilt.signum(),
                        );
                    }
                    RocketKind::LandMoon => {
                        // A Lua se aproxima e vira superfície; o
                        // alvo do pouso acompanha o arco lunar.
                        self.cosmos.moon_approach_target = 1.0;
                        self.cosmos.target_altitude = 1.0;
                        let mp = self.cosmos.moon_pos();
                        let target = Vec2::new(mp.x, self.cosmos.moon_surface_y(mp.x));
                        self.rocket.begin_landing(target, LandedOn::Moon);
                    }
                    RocketKind::LandEarth => {
                        self.cosmos.moon_approach_target = 0.0;
                        self.cosmos.return_to_earth(6.0);
                        let target = Vec2::new(self.rocket.home_x, self.ground_y());
                        self.rocket.begin_landing(target, LandedOn::Earth);
                    }
                    RocketKind::ExitRocket => {
                        self.rocket.door_target = 1.0;
                        // Piloto sai pela direita, passageiro pela
                        // esquerda (não nascem um dentro do outro).
                        let mut side = 1.0;
                        if self.rocket.pilot.as_deref() == Some(ev.actor.as_str()) {
                            self.rocket.pilot = None;
                        }
                        if self.rocket.passenger.as_deref() == Some(ev.actor.as_str()) {
                            self.rocket.passenger = None;
                            side = -1.0;
                        }
                        let exit_x = (self.rocket.pos.x + 155.0 * scale * side)
                            .clamp(42.0 * scale, width - 42.0 * scale);
                        let on_moon = self.cosmos.moon_approach > 0.85;
                        let exit_y = if on_moon {
                            self.cosmos.moon_surface_y(exit_x)
                        } else if self.cosmos.altitude < 0.3 {
                            self.ground_y()
                        } else {
                            self.rocket.pos.y
                        };
                        if let Some(a) = self.actors.iter_mut().find(|a| a.config.id == ev.actor) {
                            a.pos = Vec2::new(exit_x, exit_y);
                            a.vel = Vec2::ZERO;
                            a.grounded = on_moon || self.cosmos.altitude < 0.3;
                        }
                    }
                }
            }
            self.next_event += 1;
        }

        for a in &mut self.actors {
            a.viseme = Viseme::Closed;
            if let Some(list) = self.lipsync_map.get(&a.config.id) {
                if let Some((_, v)) = list.iter().find(|(f, _)| *f == self.frame) {
                    a.viseme = *v;
                }
            }
        }

        let pre_physics: Vec<(bool, f32)> =
            self.actors.iter().map(|a| (a.grounded, a.vel.y)).collect();
        if self.hitstop_frames > 0 {
            self.hitstop_frames -= 1;
        } else {
            // Ambiente pela altitude: vento morre com o ar,
            // gravidade cai e o chão afunda para fora do quadro.
            let air = self.cosmos.air_density();
            let grav = self.cosmos.gravity_factor();
            let ground_now = self.ground_y() + self.cosmos.altitude * self.height() * 1.25;
            // Na superfície lunar (Lua aproximada) o chão é o arco
            // da Lua e a gravidade é a dela (0,16), mesmo em
            // altitude máxima.
            let on_moon = self.cosmos.moon_approach > 0.85;
            for a in &mut self.actors {
                a.scene_wind = self.scene.wind * scale * air;
                a.gravity_scale = if on_moon { 0.16 } else { grav };
                a.ground_y = if on_moon {
                    self.cosmos.moon_surface_y(a.pos.x)
                } else if self.cosmos.altitude < 0.05 {
                    // Plano de profundidade (K3): fundo pisa mais
                    // alto, frente mais baixo, no mesmo chão em fuga.
                    ground_now + a.depth_ground_offset() * scale
                } else {
                    ground_now
                };
                if self.cosmos.altitude > 0.25 && !on_moon {
                    a.grounded = false;
                }
                // Terreno sob os pés (P7/P8), só na rua: tração,
                // velocidade, afundamento e submersão no rig.
                if self.cosmos.altitude < 0.05 && !on_moon {
                    let effect = self.environment.effect_at(a.pos.x);
                    a.terrain_traction = effect.traction;
                    a.terrain_speed_factor = effect.speed_factor;
                    a.terrain_sink = effect.sink_px;
                    a.water_submersion = if a.pos.y > ground_now - 130.0 * scale {
                        effect.submersion
                    } else {
                        0.0
                    };
                    // Cachoeira pesa sobre quem está sob a cortina:
                    // empurra para baixo e tira o pulo.
                    if effect.fall_force > 0.0 && !a.is_ko() {
                        a.vel.y += effect.fall_force * frame_dt;
                        if a.grounded {
                            a.vel.x += effect.current_x * frame_dt * 3.0;
                        }
                    }
                    // Correnteza empurra quem atravessa o rio.
                    if effect.current_x != 0.0 && a.grounded && !a.is_ko() {
                        a.vel.x += effect.current_x * frame_dt * 6.0;
                        // Quem está parado no leito é arrastado:
                        // a correnteza impõe deriva mínima.
                        let drift = effect.current_x * 0.42;
                        if (drift > 0.0 && a.vel.x < drift) || (drift < 0.0 && a.vel.x > drift) {
                            a.vel.x = drift;
                        }
                    }
                } else {
                    a.terrain_traction = 1.0;
                    a.terrain_speed_factor = 1.0;
                    a.terrain_sink = 0.0;
                    a.water_submersion = 0.0;
                }
                // Pisando no arco lunar: acompanha a superfície
                // ao andar (o chão curva, o pé não flutua).
                if on_moon && a.grounded {
                    a.pos.y = a.ground_y;
                }
            }
            // Cordas/plataformas (P9/P8): passo próprio, vento e
            // gravidade do lugar; plataforma injeta suporte no
            // rig (carrega quem está em cima) e sofre carga.
            self.ropes.gravity_scale = if on_moon { 0.16 } else { grav };
            self.ropes.wind_x = self.scene.wind.x * scale * air * 0.6;
            if self.cosmos.altitude < 0.35 {
                self.ropes.step(frame_dt);
            }
            // Objetos de rua (P5): semáforo cicla, árvore balança,
            // jato do hidrante empurra ator e objeto no arco.
            self.props.wind_x = self.scene.wind.x * scale * air;
            if self.cosmos.altitude < 0.05 && !on_moon {
                self.props.step(frame_dt);
                for a in &mut self.actors {
                    if a.is_ko() || a.action == Action::Dodge {
                        continue;
                    }
                    let body = a.pos + Vec2::new(0.0, -85.0 * scale);
                    let push = self.props.jet_push_at(body);
                    if push != Vec2::ZERO {
                        a.vel.x =
                            (a.vel.x + push.x * frame_dt).clamp(-640.0 * scale, 640.0 * scale);
                        a.vel.y += push.y * frame_dt;
                        if push.x.abs() > 700.0 * scale {
                            a.grounded = false;
                        }
                    }
                }
                for b in &mut self.physics.bodies {
                    if b.held_by.is_some() {
                        continue;
                    }
                    let push = self.props.jet_push_at(b.pos);
                    if push != Vec2::ZERO {
                        b.sleeping = false;
                        b.vel += push * frame_dt * (14.0 / (14.0 + b.mass));
                    }
                }
            }
            for a in &mut self.actors {
                if self.cosmos.altitude < 0.05 && !on_moon {
                    match self.ropes.support_at(a.pos.x, a.pos.y, a.vel.y) {
                        Some((top, vel)) => {
                            a.support_y = top;
                            a.support_vel = vel;
                        }
                        None => {
                            a.support_y = f32::INFINITY;
                            a.support_vel = Vec2::ZERO;
                        }
                    }
                } else {
                    a.support_y = f32::INFINITY;
                    a.support_vel = Vec2::ZERO;
                }
            }
            // Ponte sobre o rio: tablado em arco sustenta quem
            // atravessa (seco, sem correnteza nos pés).
            if self.cosmos.altitude < 0.05 && !on_moon {
                for a in &mut self.actors {
                    if let Some(deck_y) = self.environment.bridge_deck_y(a.pos.x) {
                        if a.pos.y <= deck_y + 26.0 * scale && a.vel.y >= -60.0 * scale {
                            a.support_y = deck_y;
                            a.support_vel = Vec2::ZERO;
                            if a.grounded {
                                a.pos.y = deck_y;
                            }
                        }
                    }
                }
            }
            // Peso balançando rápido bate em quem estiver no
            // caminho (empurrão ∝ velocidade/massa, com pausa
            // entre batidas) e lança objeto físico perto.
            // A pausa entre batidas só começa quando o peso
            // realmente acerta algo (senão ele gastava a pausa
            // no ar e atravessava a pilha de caixas sem bater).
            let mut weight_hits: Vec<(usize, Vec2, Vec2, f32)> = Vec::new();
            for (i, rope) in self.ropes.ropes.iter().enumerate() {
                let speed = rope.weight_vel.length();
                if !rope.broken && speed > 300.0 * scale && rope.hit_cooldown <= 0.0 {
                    weight_hits.push((i, rope.end(), rope.weight_vel, rope.weight_mass));
                }
            }
            for (rope_idx, end, vel, mass) in weight_hits {
                let mut hit_something = false;
                let dir = if vel.x < 0.0 { -1.0 } else { 1.0 };
                let phys = self
                    .physics
                    .apply_impact(end, (mass / 22.0).clamp(0.4, 2.6), dir);
                if phys.any() {
                    hit_something = true;
                    self.fx.spawn_dust(end, 8);
                    self.cam.add_trauma(0.3);
                }
                for a in &mut self.actors {
                    let body = a.pos + Vec2::new(0.0, -85.0 * scale);
                    if body.distance(end) < 78.0 * scale && !a.is_ko() && a.action != Action::Dodge
                    {
                        let push = vel * (0.55 + mass / 90.0);
                        a.vel.x += push.x.clamp(-520.0 * scale, 520.0 * scale);
                        a.vel.y = a.vel.y.min(-190.0 * scale);
                        a.grounded = false;
                        hit_something = true;
                        self.fx.spawn_dust(body, 10);
                        self.cam.add_trauma(0.35);
                    }
                }
                if hit_something {
                    if let Some(rope) = self.ropes.ropes.get_mut(rope_idx) {
                        rope.hit_cooldown = 0.9;
                    }
                }
            }
            // Pedreiro (06h32): o ciclo manda no ator — andar
            // até a pilha, pegar, carregar, argamassa, assentar,
            // bater e conferir nível. Sem evento novo no roteiro.
            if self.house.manual_mason {
                if let Some(mason_id) = self.mason_actor.clone() {
                    if let Some(idx) = self.actors.iter().position(|a| a.config.id == mason_id) {
                        let actor_x = self.actors[idx].pos.x;
                        let cmd = self.house.mason_step(frame_dt, actor_x);
                        let a = &mut self.actors[idx];
                        if !a.is_ko() {
                            let action = match cmd.action {
                                MasonAction::Walk => Action::Walk,
                                MasonAction::Carry => {
                                    if (cmd.target_x - a.pos.x).abs() > 18.0 * scale {
                                        Action::Walk
                                    } else {
                                        Action::Carry
                                    }
                                }
                                MasonAction::Crouch => Action::Crouch,
                                MasonAction::Build => Action::Build,
                                MasonAction::Idle => Action::Idle,
                                MasonAction::Climb => Action::Climb,
                                MasonAction::Drink => Action::Idle,
                                MasonAction::PushCart => Action::Walk,
                            };
                            if a.action != action {
                                a.set_action(action);
                            }
                            a.facing = cmd.facing;
                            let dx = cmd.target_x - a.pos.x;
                            a.sweat = cmd.fatigue;
                            if cmd.support_y.is_finite() {
                                a.support_y = cmd.support_y;
                                a.support_vel = Vec2::ZERO;
                                if matches!(cmd.action, MasonAction::Climb) {
                                    a.pos.y = cmd.support_y;
                                    a.vel.y = 0.0;
                                    a.grounded = true;
                                }
                            }
                            a.desired_vx = if matches!(
                                cmd.action,
                                MasonAction::Walk | MasonAction::Carry | MasonAction::PushCart
                            ) {
                                (dx * 3.2).clamp(-275.0 * scale, 275.0 * scale)
                            } else {
                                0.0
                            };
                            if a.grounded {
                                a.vel.x = a.desired_vx;
                            }
                            if cmd.carrying_brick {
                                a.carry_mass = 9.0;
                                a.carry_half = Vec2::new(19.0, 8.0);
                            }
                        }
                    }
                }
            }
            for _ in 0..PHYSICS_SUBSTEPS {
                for a in &mut self.actors {
                    a.step_physics(sub_dt);
                }
                for i in 0..self.actors.len() {
                    if self.actors[i].pose.impact_triggered {
                        let strike_dir = self.actors[i].facing;
                        let is_heavy = self.actors[i].action == Action::Kick;
                        let hit_pos = if is_heavy {
                            self.actors[i].pose.right_foot
                        } else {
                            self.actors[i].pose.right_hand
                        };
                        // Alcance medido do membro que golpeia
                        // (pé no chute, mão no soco) — antes o
                        // chute usava a mão e errava de perto.
                        let strike_x = hit_pos.x;
                        let aura = self.actors[i].config.aura_color;
                        let mut hit_any = false;
                        let mut victim_id: Option<String> = None;
                        for j in 0..self.actors.len() {
                            if i == j {
                                continue;
                            }
                            let dx = self.actors[j].pos.x - strike_x;
                            // Esquiva de verdade: Dodge no instante
                            // do impacto não apanha; caído em KO
                            // também não (sem bater em quem caiu).
                            let evades =
                                self.actors[j].action == Action::Dodge || self.actors[j].is_ko();
                            if !evades
                                && dx.abs() < 155.0 * scale
                                && (dx * strike_dir >= -35.0 * scale)
                            {
                                hit_any = true;
                                victim_id = Some(self.actors[j].config.id.clone());
                                // Dano real (item 12): soco 12 HP,
                                // chute 22 HP; empurrão/reação/KO
                                // proporcionais dentro do rig.
                                let report = self.actors[j].apply_damage(
                                    if is_heavy { 22.0 } else { 12.0 },
                                    Vec2::new(
                                        strike_dir * scale * 310.0,
                                        scale * if is_heavy { -250.0 } else { -210.0 },
                                    ),
                                );
                                if report.knocked_out_now {
                                    self.cam.impact_flash = self.cam.impact_flash.max(0.9);
                                    self.hitstop_frames = self.hitstop_frames.max(4);
                                }
                                let pos = self.actors[j].pos;
                                self.fx.spawn_dust(pos, if is_heavy { 12 } else { 6 });
                            }
                        }
                        // O golpe também bate no cenário: soco racha,
                        // chute derruba poste/carro e andar fraco.
                        let world_report = self.world.apply_impact(
                            hit_pos,
                            if is_heavy { 0.9 } else { 0.45 },
                            strike_dir,
                        );
                        let house_report = self.house.apply_impact(
                            hit_pos,
                            if is_heavy { 0.9 } else { 0.45 },
                            strike_dir,
                        );
                        if house_report.damage > 0.05 {
                            self.fx.spawn_dust(hit_pos, 8);
                        }
                        let vehicle_report = self.vehicle.apply_impact(
                            hit_pos,
                            if is_heavy { 0.9 } else { 0.45 },
                            strike_dir,
                        );
                        let rocket_report = self.rocket.apply_impact(
                            hit_pos,
                            if is_heavy { 0.9 } else { 0.45 },
                            strike_dir,
                        );
                        // O golpe também lança caixa/bola/barril (P1).
                        let phys_report = self.physics.apply_impact(
                            hit_pos,
                            if is_heavy { 0.9 } else { 0.45 },
                            strike_dir,
                        );
                        // Golpe no chão também bate no terreno:
                        // chute racha o gelo, soco espirra a água.
                        if hit_pos.y > self.ground_y() - 120.0 * scale {
                            let terrain = self
                                .environment
                                .damage_at(hit_pos.x, if is_heavy { 0.9 } else { 0.45 });
                            if terrain.broken {
                                self.cam.add_trauma(0.45);
                                self.fx.spawn_dust(hit_pos, 14);
                            }
                        }
                        // Golpe balança/fere corda e racha plataforma.
                        let rope_report = self.ropes.apply_impact(
                            hit_pos,
                            if is_heavy { 0.9 } else { 0.45 },
                            strike_dir,
                        );
                        if rope_report.rope_cut || rope_report.platform_broken {
                            self.cam.add_trauma(0.45);
                            self.fx.spawn_dust(hit_pos, 12);
                        }
                        // Golpe também bate nos objetos de rua:
                        // poste pisca, placa gira, lixeira tomba,
                        // hidrante vaza/estoura, árvore solta folha.
                        let prop_report = self.props.apply_impact(
                            hit_pos,
                            if is_heavy { 0.9 } else { 0.45 },
                            strike_dir,
                        );
                        if prop_report.any() {
                            self.fx.spawn_dust(hit_pos, 8);
                            self.cam
                                .add_trauma(if prop_report.broken_now { 0.5 } else { 0.22 });
                        }
                        if phys_report.any() {
                            self.fx.spawn_dust(hit_pos, 8);
                            self.cam.add_trauma(0.28);
                            for spot in &phys_report.exploded {
                                self.fx.spawn_explosion(*spot, 2.4);
                                self.cam.add_trauma(0.55);
                            }
                        }
                        if rocket_report.any() {
                            self.fx.spawn_sparks(
                                hit_pos,
                                Color::rgba(255, 210, 125, 255),
                                9,
                                strike_dir,
                            );
                            self.cam.add_trauma(0.32);
                            if rocket_report.destroyed_now {
                                self.fx.spawn_explosion(self.rocket.center(), 2.2);
                            }
                        }
                        if vehicle_report.any() {
                            self.fx.spawn_sparks(
                                hit_pos,
                                Color::rgba(255, 205, 120, 255),
                                8,
                                strike_dir,
                            );
                            self.cam.add_trauma(0.3);
                        }
                        if world_report.damage > 0.05 {
                            self.fx.spawn_dust(hit_pos, if is_heavy { 14 } else { 7 });
                            self.cam.add_trauma(
                                (world_report.trauma() * 0.7 * self.destruction_params.shake_scale)
                                    .clamp(0.0, 1.0),
                            );
                        }
                        if hit_any {
                            self.fx.spawn_impact(hit_pos, aura);
                            self.fx.spawn_sparks(
                                hit_pos,
                                aura,
                                if is_heavy { 16 } else { 9 },
                                strike_dir,
                            );
                            self.cam.add_trauma(if is_heavy { 1.0 } else { 0.7 });
                            if self.cam.mode == CameraMode::ImpactZoom {
                                // O zoom dramático persegue quem apanhou.
                                self.cam_subject = victim_id.clone();
                            }
                            if is_heavy {
                                self.cam.impact_flash = 0.88;
                                self.hitstop_frames = self.hitstop_frames.max(3);
                            }
                        }
                    }
                }
                // Paredes: bate e volta amortecido (restituição 0,45)
                // quando chega rápido; encostar devagar só para. Quem
                // corria para a parede e perdeu o embalo volta a Idle
                // em vez de correr no lugar contra a parede.
                let pad = 42.0 * scale;
                let max_x = width - pad;
                for idx in 0..self.actors.len() {
                    let mut dust_at: Option<Vec2> = None;
                    {
                        let a = &mut self.actors[idx];
                        if a.pos.x < pad {
                            a.pos.x = pad;
                            if a.vel.x < -120.0 * scale {
                                a.vel.x = -a.vel.x * 0.45;
                                dust_at = Some(a.pos);
                            } else if a.vel.x < 0.0 {
                                a.vel.x = 0.0;
                            }
                        } else if a.pos.x > max_x {
                            a.pos.x = max_x;
                            if a.vel.x > 120.0 * scale {
                                a.vel.x = -a.vel.x * 0.45;
                                dust_at = Some(a.pos);
                            } else if a.vel.x > 0.0 {
                                a.vel.x = 0.0;
                            }
                        }
                        if matches!(a.action, Action::Walk | Action::Run)
                            && a.vel.x.abs() < 25.0 * scale
                            && (a.pos.x <= pad + 0.01 || a.pos.x >= max_x - 0.01)
                        {
                            a.set_action(Action::Idle);
                        }
                    }
                    if let Some(pos) = dust_at {
                        self.fx.spawn_dust(pos, 6);
                    }
                }
                // Colisão ator×ator: separa sem atravessar e troca
                // momento com restituição 0,35 (massas iguais) só
                // quando estão se aproximando — quem já está se
                // afastando não ganha impulso fantasma. Sem colisão
                // se os pés de um já passaram da altura do quadril do
                // outro (pulo por cima atravessa).
                let min_dist = 96.0 * scale;
                for i in 0..self.actors.len() {
                    for j in (i + 1)..self.actors.len() {
                        let dx = self.actors[j].pos.x - self.actors[i].pos.x;
                        let dy = (self.actors[j].pos.y - self.actors[i].pos.y).abs();
                        if dx.abs() < min_dist && dy < 90.0 * scale {
                            let push = (min_dist - dx.abs()) * 0.5;
                            let dir = if dx >= 0.0 { 1.0 } else { -1.0 };
                            self.actors[i].pos.x -= dir * push;
                            self.actors[j].pos.x += dir * push;
                            let rel = (self.actors[j].vel.x - self.actors[i].vel.x) * dir;
                            if rel < 0.0 {
                                let impulse = -(1.0 + 0.35) * rel * 0.5;
                                self.actors[i].vel.x -= dir * impulse;
                                self.actors[j].vel.x += dir * impulse;
                                for k in [i, j] {
                                    if matches!(self.actors[k].action, Action::Walk | Action::Run)
                                        && self.actors[k].vel.x.abs() < 25.0 * scale
                                    {
                                        self.actors[k].set_action(Action::Idle);
                                    }
                                }
                            }
                        }
                    }
                }
                // Flutuação no espaço: limites suaves do quadro
                // devolvem o ator com quique amortecido (sem sair
                // da tela nem colar no teto/chão invisível).
                if self.cosmos.altitude > 0.25 && self.cosmos.moon_approach <= 0.85 {
                    let top = 190.0 * scale;
                    let bottom = self.height() - 120.0 * scale;
                    for a in &mut self.actors {
                        if a.pos.y < top {
                            a.pos.y = top;
                            if a.vel.y < 0.0 {
                                a.vel.y = -a.vel.y * 0.55;
                            }
                        } else if a.pos.y > bottom {
                            a.pos.y = bottom;
                            if a.vel.y > 0.0 {
                                a.vel.y = -a.vel.y * 0.55;
                            }
                        }
                    }
                }
                self.fx
                    .step_with_wind(sub_dt, self.scene.wind * scale * self.cosmos.air_density());
            }
        }

        // Cenário destrutível avança (escombros, estresse em cadeia,
        // postes tombando) mesmo no hitstop: a poeira não congela.
        self.world.step(frame_dt);
        for ev in self.world.take_pending_collapses() {
            self.fx.spawn_dust(ev.pos, (26.0 * ev.magnitude) as usize);
            self.fx
                .spawn_smoke(ev.pos, (10.0 * ev.magnitude) as usize, true);
            self.cam.add_trauma(
                (0.55 * ev.magnitude * self.destruction_params.shake_scale).clamp(0.0, 1.0),
            );
        }
        // Pouso levanta poeira proporcional à queda; pouso pesado
        // também escava cratera pequena.
        for i in 0..self.actors.len() {
            if let Some(&(was_grounded, vy_before)) = pre_physics.get(i) {
                let a = &self.actors[i];
                if !was_grounded && a.grounded && vy_before > 260.0 * scale {
                    self.fx.spawn_landing_dust(a.pos, vy_before / scale);
                    // Pouso na água/lama: respingo proporcional.
                    let pos = a.pos;
                    self.environment
                        .splash(pos.x, (vy_before / scale / 420.0).clamp(0.4, 2.4));
                }
                if !was_grounded && a.grounded && vy_before > 780.0 * scale {
                    let cr = ((vy_before / scale - 700.0) * 0.09).clamp(24.0, 90.0) * scale;
                    self.world.add_crater(a.pos.x, cr, cr * 0.18);
                    self.fx.spawn_dust(a.pos, 12);
                    self.cam.add_trauma(0.35);
                }
                // Queda brutal machuca (item 12): acima de
                // 950 px/s o pouso tira HP proporcional.
                if !was_grounded && a.grounded && vy_before > 950.0 * scale && !a.is_ko() {
                    let amount = ((vy_before / scale - 950.0) / 45.0).clamp(1.0, 25.0);
                    self.actors[i].apply_damage(amount, Vec2::ZERO);
                }
            }
        }

        // Emissão contínua por taxa/segundo: poeira atrás de quem
        // corre no chão e brasas subindo de quem carrega aura.
        self.emit_acc += frame_dt * 26.0;
        while self.emit_acc >= 1.0 {
            self.emit_acc -= 1.0;
            let runners: Vec<(Vec2, f32)> = self
                .actors
                .iter()
                .filter(|a| a.grounded && a.vel.x.abs() > 300.0 * scale)
                .map(|a| (a.pos, a.vel.x))
                .collect();
            for (pos, vx) in runners {
                self.fx.spawn_run_dust(pos, vx, 1);
            }
            let charged: Vec<(Vec2, Color)> = self
                .actors
                .iter()
                .filter(|a| a.aura_level > 0.25)
                .map(|a| (a.pos, a.config.aura_color))
                .collect();
            for (pos, color) in charged {
                self.fx.spawn_aura_motes(pos, color, 1);
            }
        }
        // Céu avança: vento empurra as camadas, nuvem se reforma.
        self.sky.step(
            frame_dt,
            self.scene.wind.x * scale * self.cosmos.air_density(),
        );
        self.cosmos.step(frame_dt);
        // Obra avança (tijolos, betoneira, porta, peças quebradas);
        // casa pronta solta poeira de festa e um tremor leve.
        self.house.step(frame_dt);
        if self.house.take_completed() {
            let c = Vec2::new(self.house.center_x, self.house.wall_top());
            self.fx
                .spawn_dust(Vec2::new(self.house.center_x, self.ground_y()), 22);
            self.fx
                .spawn_sparks(c, Color::rgba(255, 214, 110, 255), 22, 0.0);
            self.cam.add_trauma(0.22);
        }

        // Carro avança (motor/freio/suspensão/derrapagem) e os
        // ocupantes vão sentados dentro dele; poeira de derrapagem,
        // escapamento e fumaça de motor danificado.
        self.vehicle.step(frame_dt);
        if self.vehicle.active {
            let driver_id = self.vehicle.driver.clone();
            let passenger_id = self.vehicle.passenger.clone();
            for (occupant, is_driver) in [(driver_id, true), (passenger_id, false)] {
                if let Some(id) = occupant {
                    let seat = self.vehicle.seat_pos(is_driver);
                    let vx = self.vehicle.vx;
                    let facing = self.vehicle.facing;
                    if let Some(a) = self.actors.iter_mut().find(|a| a.config.id == id) {
                        a.pos = seat;
                        a.vel.x = vx;
                        a.vel.y = 0.0;
                        a.facing = facing;
                        a.grounded = true;
                    }
                }
            }
            let rate = (if self.vehicle.skidding() { 34.0 } else { 0.0 })
                + self.vehicle.smoke_rate()
                + if self.vehicle.throttle.abs() > 0.4 && self.vehicle.speed() < 200.0 * scale {
                    12.0
                } else {
                    0.0
                };
            self.vehicle.emit_acc += frame_dt * rate;
            while self.vehicle.emit_acc >= 1.0 {
                self.vehicle.emit_acc -= 1.0;
                let rear = Vec2::new(
                    self.vehicle.x - 150.0 * scale * self.vehicle.facing,
                    self.ground_y() - 8.0 * scale,
                );
                if self.vehicle.smoke_rate() > 0.0 {
                    let hood = Vec2::new(
                        self.vehicle.x + 120.0 * scale * self.vehicle.facing,
                        self.ground_y() - 78.0 * scale,
                    );
                    self.fx.spawn_smoke(hood, 1, true);
                } else {
                    self.fx.spawn_dust(rear, 1);
                }
            }
        }

        // Foguete avança sincronizado com o cosmos: ignição na rua
        // sobe a altitude (cidade afunda, ar/gravidade caem),
        // pouso na Lua aproxima a superfície, retorno desce a
        // altitude e pousa na plataforma. Ocupantes vão sentados
        // nas janelas; exaustão/fumaça saem do bocal.
        if self.rocket.active {
            if self.rocket.mode == RocketMode::Landing {
                match self.rocket.landing_on {
                    LandedOn::Moon => {
                        let mp = self.cosmos.moon_pos();
                        self.rocket.landing_target =
                            Vec2::new(mp.x, self.cosmos.moon_surface_y(mp.x) + 2.0 * scale);
                    }
                    LandedOn::Earth => {
                        // Enquanto a altitude não desceu, segura
                        // alto esperando a cidade voltar; depois
                        // desce para a plataforma na rua.
                        self.rocket.landing_target = if self.cosmos.altitude > 0.25 {
                            Vec2::new(self.rocket.home_x, self.height() * 0.70)
                        } else {
                            Vec2::new(self.rocket.home_x, self.ground_y())
                        };
                    }
                    LandedOn::None => {}
                }
            }
            if self.rocket.airborne()
                && self.rocket.mode == RocketMode::Flying
                && self.rocket.throttle > 0.25
                && self.cosmos.moon_approach < 0.5
            {
                self.cosmos.target_altitude = 1.0;
                self.cosmos.climb_rate = 0.15;
            }
            let on_moon = self.cosmos.moon_approach > 0.85;
            let env = RocketEnv {
                gravity_factor: if on_moon {
                    0.16
                } else {
                    self.cosmos.gravity_factor()
                },
                air_density: self.cosmos.air_density(),
                floor_y: if on_moon {
                    Some(self.cosmos.moon_surface_y(self.rocket.pos.x))
                } else if self.cosmos.altitude < 0.35 {
                    Some(self.ground_y())
                } else {
                    None
                },
            };
            self.rocket.step(frame_dt, env);
            if self.rocket.take_just_landed() {
                let base = self.rocket.pos;
                self.fx.spawn_landing_dust(base, 620.0);
                self.fx.spawn_smoke(base, 10, false);
                self.cam.add_trauma(0.38);
            }
            // Destruído com gente dentro: ocupantes ejetados.
            if self.rocket.destroyed
                && (self.rocket.pilot.is_some() || self.rocket.passenger.is_some())
            {
                for id in [self.rocket.pilot.take(), self.rocket.passenger.take()]
                    .into_iter()
                    .flatten()
                {
                    let c = self.rocket.center();
                    if let Some(a) = self.actors.iter_mut().find(|a| a.config.id == id) {
                        a.pos = c;
                        a.vel = Vec2::new(160.0 * scale, -240.0 * scale);
                        a.grounded = false;
                    }
                }
            }
            let pilot_id = self.rocket.pilot.clone();
            let passenger_id = self.rocket.passenger.clone();
            for (occupant, is_pilot) in [(pilot_id, true), (passenger_id, false)] {
                if let Some(id) = occupant {
                    let seat = self.rocket.seat_pos(is_pilot);
                    let vel = self.rocket.vel;
                    if let Some(a) = self.actors.iter_mut().find(|a| a.config.id == id) {
                        a.pos = seat;
                        a.vel = vel;
                        a.facing = 1.0;
                        a.grounded = true;
                    }
                }
            }
            let exhaust_rate = if self.rocket.destroyed {
                0.0
            } else {
                self.rocket.throttle * 115.0 + self.rocket.smoke_rate()
            };
            self.rocket.emit_acc += frame_dt * exhaust_rate;
            while self.rocket.emit_acc >= 1.0 {
                self.rocket.emit_acc -= 1.0;
                if self.rocket.throttle > 0.03 {
                    let nozzle = self.rocket.nozzle_pos();
                    let dir = self.rocket.nose_dir() * -1.0;
                    let throttle = self.rocket.throttle;
                    self.fx.spawn_exhaust(nozzle, dir, 1, throttle);
                } else if self.rocket.smoke_rate() > 0.0 {
                    let c = self.rocket.center();
                    self.fx.spawn_smoke(c, 1, true);
                }
            }
        }

        // Terreno avança (ondas, bolhas, respingo, recongelar)
        // e quem anda na água/lama levanta respingo contínuo.
        self.environment.step(frame_dt);
        if self.cosmos.altitude < 0.05 {
            let splashes: Vec<(f32, f32)> = self
                .actors
                .iter()
                .filter(|a| a.grounded && a.vel.x.abs() > 130.0 * scale)
                .filter_map(|a| {
                    let effect = self.environment.effect_at(a.pos.x);
                    match effect.kind {
                        Some(TerrainKind::Water)
                        | Some(TerrainKind::River)
                        | Some(TerrainKind::Waterfall)
                        | Some(TerrainKind::Mud) => {
                            Some((a.pos.x, (a.vel.x.abs() / scale / 520.0).clamp(0.3, 1.1)))
                        }
                        _ => None,
                    }
                })
                .collect();
            // Taxa contida: respingo de passada, não fonte.
            if self.frame.is_multiple_of(7) {
                for (x, strength) in splashes {
                    self.environment.splash(x, strength);
                }
            }
        }

        // Objetos físicos avançam em passo fixo (240 Hz) com a
        // gravidade do lugar (rua/Lua/espaço) e o chão afundando
        // com a altitude; ator correndo empurra o que está no caminho.
        {
            let on_moon = self.cosmos.moon_approach > 0.85;
            self.physics.gravity_factor = if on_moon {
                0.16
            } else {
                self.cosmos.gravity_factor()
            };
            self.physics.ground_y = if on_moon {
                self.cosmos.moon_surface_y(self.width() * 0.5)
            } else {
                self.ground_y() + self.cosmos.altitude * self.height() * 1.25
            };
            // Carregar (P2): sincroniza massa/tamanho no rig
            // (pose inclinada, mãos no objeto), freia quem anda
            // pesado, ancora o corpo nas mãos e larga o objeto
            // se o ator apanhou/KO (mão abre no impacto).
            for idx in 0..self.actors.len() {
                let held = self.physics.held_index(idx as u32);
                match held {
                    Some(bi) => {
                        let (mass, half) = {
                            let b = &self.physics.bodies[bi];
                            (b.mass, b.half)
                        };
                        let a = &mut self.actors[idx];
                        a.carry_mass = mass;
                        a.carry_half = half * (1.0 / scale);
                        if a.is_ko() || a.action == Action::HitReact {
                            let vel =
                                a.vel * 0.4 + Vec2::new(a.facing * 40.0 * scale, -60.0 * scale);
                            self.physics.release_held(idx as u32, vel, a.facing * 1.4);
                            a.carry_mass = 0.0;
                            a.carry_half = Vec2::ZERO;
                        } else {
                            if a.grounded && matches!(a.action, Action::Walk | Action::Run) {
                                let cap = (if a.action == Action::Run {
                                    460.0
                                } else {
                                    175.0
                                }) * carry_speed_factor(mass)
                                    * scale;
                                a.vel.x = a.vel.x.clamp(-cap, cap);
                            }
                            let anchor = carry_anchor(a.pos, a.facing, half, scale);
                            let vel = a.vel;
                            self.physics.update_held(idx as u32, anchor, vel, frame_dt);
                        }
                    }
                    None => {
                        let mason_carrying = self.house.manual_mason
                            && self.house.carrying_brick
                            && self.mason_actor.as_deref()
                                == Some(self.actors[idx].config.id.as_str());
                        if mason_carrying {
                            self.actors[idx].carry_mass = 9.0;
                            self.actors[idx].carry_half = Vec2::new(19.0, 8.0);
                        } else {
                            self.actors[idx].carry_mass = 0.0;
                            self.actors[idx].carry_half = Vec2::ZERO;
                        }
                    }
                }
            }
            // Terreno nos corpos rígidos: tração do chão e
            // empuxo da água (caixa boia, bola desliza no gelo).
            if self.cosmos.altitude < 0.05 {
                self.physics.terrain_zones = self.environment.friction_zones();
                self.physics.water_zones = self.environment.water_zones();
                self.physics.current_zones = self.environment.current_zones();
            } else {
                self.physics.terrain_zones.clear();
                self.physics.water_zones.clear();
                self.physics.current_zones.clear();
            }
            let pushes: Vec<(Vec2, Vec2)> = self.actors.iter().map(|a| (a.pos, a.vel)).collect();
            for (pos, vel) in pushes {
                self.physics.push_from_actor(pos, vel);
            }
            self.physics.step(frame_dt);
        }
        // Física 3D (rodada 30): corpos Vec3 colidem com prédios,
        // casa e carro como caixas sólidas do cenário.
        if self.script.world_3d && self.cosmos.altitude < 0.05 {
            use anime_core::Vec3;
            use anime_fx::Collider3D;
            let mut colliders: Vec<Collider3D> = self
                .world
                .buildings
                .iter()
                .filter(|b| b.standing)
                .map(|b| Collider3D {
                    min: Vec3::new(b.x, 0.0, -365.0),
                    max: Vec3::new(b.x + b.width, b.height(), -235.0),
                })
                .collect();
            if self.house.active {
                colliders.push(Collider3D {
                    min: Vec3::new(self.house.center_x - 135.0, 0.0, -275.0),
                    max: Vec3::new(self.house.center_x + 135.0, 190.0, -105.0),
                });
            }
            if self.vehicle.active {
                colliders.push(Collider3D {
                    min: Vec3::new(self.vehicle.x - 170.0, 0.0, 0.0),
                    max: Vec3::new(self.vehicle.x + 170.0, 146.0, 118.0),
                });
            }
            self.physics3d.colliders = colliders;
            // Cratera escava até o subsolo (rodada 33): o
            // buraco da destruição vira tigela física 3D —
            // corpo cai/rola para dentro, nada flutua na rua.
            self.physics3d.pits = self
                .world
                .craters
                .iter()
                .map(|c| anime_fx::Pit3D {
                    x: c.x,
                    z: 10.0,
                    radius: c.radius,
                    depth: anime_fx::pit_depth(c.depth),
                })
                .collect();
            self.physics3d.step(frame_dt);
        }

        // Projéteis e escudos (P6): trajetória com gravidade do
        // lugar, ricochete, reflexão no escudo, dano no
        // personagem, impulso no objeto físico e explosão no
        // impacto final (que também empurra os objetos perto).
        {
            let on_moon = self.cosmos.moon_approach > 0.85;
            self.projectiles.gravity_factor = if on_moon {
                0.16
            } else {
                self.cosmos.gravity_factor()
            };
            self.projectiles.ground_y = if on_moon {
                self.cosmos.moon_surface_y(self.width() * 0.5)
            } else {
                self.ground_y() + self.cosmos.altitude * self.height() * 1.25
            };
            let actor_targets: Vec<ActorTarget> = self
                .actors
                .iter()
                .map(|a| ActorTarget {
                    center: a.pos + Vec2::new(0.0, -95.0 * scale),
                    radius: 54.0 * scale,
                    dodging: a.action == Action::Dodge,
                    ko: a.is_ko(),
                })
                .collect();
            let body_targets: Vec<BodyTarget> = self
                .physics
                .bodies
                .iter()
                .map(|b| BodyTarget {
                    center: b.pos,
                    half: b.half,
                    held: b.is_held(),
                })
                .collect();
            let hits = self
                .projectiles
                .step(frame_dt, &actor_targets, &body_targets);
            for hit in hits {
                match hit {
                    ProjectileHit::Actor {
                        idx,
                        pos,
                        vel,
                        force,
                        damage,
                    } => {
                        self.fx.spawn_explosion(pos, force * 0.55);
                        self.cam.add_trauma((0.22 + force * 0.09).clamp(0.0, 0.85));
                        self.hitstop_frames = self.hitstop_frames.max(2);
                        if let Some(a) = self.actors.get_mut(idx) {
                            let dir = vel.normalized();
                            let impulse = Vec2::new(
                                dir.x * (300.0 + force * 55.0) * scale,
                                (-150.0 - force * 22.0) * scale,
                            );
                            a.apply_damage(damage, impulse);
                        }
                    }
                    ProjectileHit::Dodged { pos, .. } => {
                        self.fx
                            .spawn_sparks(pos, Color::rgba(220, 240, 255, 255), 8, 0.0);
                        self.cam.speed_lines = self.cam.speed_lines.max(0.55);
                    }
                    ProjectileHit::Body {
                        pos, vel, force, ..
                    } => {
                        // Impulso de verdade no corpo rígido, na
                        // direção do tiro: caixa voa/gira, barril
                        // pode detonar.
                        let dir = if vel.x < 0.0 { -1.0 } else { 1.0 };
                        let mut phys = self.physics.apply_impact(pos, force * 0.85, dir);
                        let mut chain = 0;
                        while !phys.exploded.is_empty() && chain < 4 {
                            chain += 1;
                            let spots = std::mem::take(&mut phys.exploded);
                            for spot in spots {
                                self.fx.spawn_explosion(spot, 2.4);
                                self.cam.add_trauma(0.55);
                                let secondary = self.physics.apply_blast(spot, 340.0 * scale, 3.4);
                                phys.exploded.extend(secondary.exploded);
                            }
                        }
                        self.fx
                            .spawn_sparks(pos, Color::rgba(255, 214, 130, 255), 12, 0.0);
                        self.cam.add_trauma(0.25);
                    }
                    ProjectileHit::Ricochet { pos, .. } => {
                        self.fx
                            .spawn_sparks(pos, Color::rgba(200, 230, 255, 255), 7, 0.0);
                        self.fx.spawn_dust(pos, 5);
                    }
                    ProjectileHit::Reflected { pos, force, .. } => {
                        self.fx
                            .spawn_sparks(pos, Color::rgba(235, 245, 255, 255), 18, 0.0);
                        self.cam.impact_flash = self.cam.impact_flash.max(0.28);
                        self.cam.add_trauma((0.18 + force * 0.05).clamp(0.0, 0.6));
                        self.hitstop_frames = self.hitstop_frames.max(1);
                    }
                    ProjectileHit::ShieldBroken { pos, .. } => {
                        self.fx.spawn_explosion(pos, 1.5);
                        self.cam.impact_flash = self.cam.impact_flash.max(0.55);
                        self.cam.add_trauma(0.65);
                        self.hitstop_frames = self.hitstop_frames.max(3);
                    }
                    ProjectileHit::Exploded { pos, force } => {
                        self.fx.spawn_explosion(pos, force * 0.7);
                        self.cam.add_trauma((0.16 + force * 0.07).clamp(0.0, 0.8));
                        if self.cosmos.altitude <= 0.35 {
                            let mut phys =
                                self.physics.apply_blast(pos, 190.0 * scale, force * 0.8);
                            let mut chain = 0;
                            while !phys.exploded.is_empty() && chain < 4 {
                                chain += 1;
                                let spots = std::mem::take(&mut phys.exploded);
                                for spot in spots {
                                    self.fx.spawn_explosion(spot, 2.4);
                                    self.cam.add_trauma(0.55);
                                    let secondary =
                                        self.physics.apply_blast(spot, 340.0 * scale, 3.4);
                                    phys.exploded.extend(secondary.exploded);
                                }
                            }
                        }
                    }
                }
            }
        }

        // Carga nas plataformas: quem ficou em cima de
        // plataforma ferida acaba derrubando ela (e cai junto).
        let standing: Vec<(f32, f32)> = self
            .actors
            .iter()
            .filter(|a| a.grounded && a.support_y.is_finite())
            .map(|a| (a.pos.x, a.pos.y))
            .collect();
        for (x, y) in standing {
            if self.ropes.load_platform_at(x, y, frame_dt) {
                self.cam.add_trauma(0.5);
                self.fx.spawn_dust(Vec2::new(x, y), 14);
            }
        }

        // Câmera com comportamento por modo, todo frame (não só no
        // evento): Wide enquadra o grupo com pan+lookahead, CloseUp e
        // ImpactZoom perseguem o ator com antecipação pela velocidade.
        let (desired_focus, desired_pos) = self.camera_targets(scale);
        self.cam.update(frame_dt, desired_focus, desired_pos);

        self.clock = time;
        self.frame += 1;
    }

    /// Alvos da câmera neste frame: (foco do zoom, pan do mundo).
    fn camera_targets(&self, scale: f32) -> (Vec2, Vec2) {
        let w = self.width();
        let h = self.height();
        let center = Vec2::new(w * 0.5, h * 0.5);
        if self.actors.is_empty() {
            return (center, Vec2::ZERO);
        }
        match self.cam.mode {
            CameraMode::Wide => {
                let n = self.actors.len() as f32;
                let mid_x = self.actors.iter().map(|a| a.pos.x).sum::<f32>() / n;
                let avg_vx = self.actors.iter().map(|a| a.vel.x).sum::<f32>() / n;
                // Pan suave com lookahead, limitado para o mundo nunca
                // sair da tela (parallax acompanha via cam.pos).
                let pan_x = (mid_x + avg_vx * 0.18 - center.x).clamp(-150.0 * scale, 150.0 * scale);
                (
                    Vec2::new(mid_x, self.ground_y() - 110.0 * scale),
                    Vec2::new(pan_x, 0.0),
                )
            }
            CameraMode::CloseUp | CameraMode::ImpactZoom => {
                let subject = self
                    .cam_subject
                    .as_ref()
                    .and_then(|id| self.actors.iter().find(|a| &a.config.id == id))
                    .unwrap_or(&self.actors[0]);
                // Foco entre cabeça e pés (não na cabeça: o zoom não
                // corta mais o topo no pulo) + lookahead da velocidade.
                let focus = Vec2::new(
                    subject.pos.x + subject.vel.x * 0.22,
                    subject.pos.y - 100.0 * scale + subject.vel.y * 0.10,
                );
                (focus, Vec2::ZERO)
            }
        }
    }

    /// Avança `dt` segundos a partir do instante atual.
    pub fn step(&mut self, dt: f32) {
        self.seek(self.clock + dt.max(0.0));
    }

    /// Vai para o instante `t`: para frente continua de onde está, para
    /// trás reseta e avança de novo (determinístico).
    pub fn seek(&mut self, t: f32) {
        // NaN/infinito não envenena o relógio da simulação.
        if !t.is_finite() {
            return;
        }
        let target = t.clamp(0.0, self.script.duration);
        if target + 0.0001 < self.clock {
            self.reset();
        }
        let frame_dt = 1.0 / self.fps() as f32;
        while self.frame < self.total_frames() && (self.frame as f32 * frame_dt) <= target + 0.0001
        {
            self.tick_frame();
        }
        self.clock = target;
    }

    /// Fotografia desenhável do quadro atual (item 14): tudo que o
    /// desenho lê, clonado, para vários quadros serem desenhados em
    /// paralelo enquanto a simulação avança em sequência. O desenho
    /// é o mesmo código do `render_to` — pixel idêntico.
    fn snapshot(&self) -> FrameSnapshot {
        FrameSnapshot {
            width: self.width(),
            height: self.height(),
            ground_y: self.ground_y(),
            clock: self.clock,
            cam: self.cam.clone(),
            actors: self.actors.clone(),
            rigs: self.rigs.clone(),
            fx: self.fx.clone(),
            subtitle: self.subtitle().map(str::to_string),
            scene: self.scene,
            world: self.world.clone(),
            sky: self.sky.clone(),
            cosmos: self.cosmos.clone(),
            house: self.house.clone(),
            vehicle: self.vehicle.clone(),
            rocket: self.rocket.clone(),
            physics: self.physics.clone(),
            projectiles: self.projectiles.clone(),
            environment: self.environment.clone(),
            ropes: self.ropes.clone(),
            props: self.props.clone(),
            physics3d: self.physics3d.clone(),
        }
    }

    /// Desenha o frame atual no pixmap (dimensões já escaladas).
    pub fn render_to(&self, pixmap: &mut Pixmap) {
        // Chuva cai das nuvens de tempestade: dissipá-las faz a
        // chuva parar na mesma proporção.
        let mut scene = self.scene;
        scene.rain_intensity *= self.sky.rain_factor() * self.cosmos.air_density();
        if self.cosmos.altitude > 0.45 {
            scene.rain_intensity = 0.0; // acima das nuvens não chove
        }
        render_frame_with_props(
            pixmap,
            self.width(),
            self.height(),
            self.ground_y(),
            self.clock,
            &self.cam,
            &self.actors,
            &self.rigs,
            &self.fx,
            self.subtitle(),
            &scene,
            &self.world,
            &self.sky,
            &self.cosmos,
            &self.house,
            &self.vehicle,
            &self.rocket,
            &self.physics,
            &self.projectiles,
            &self.environment,
            &self.ropes,
            &self.props,
            &self.physics3d,
        );
    }
}

/// Quadro fotografado para desenho paralelo (item 14). Espelha os
/// campos que `EpisodeSimulation::render_to` passa ao desenho;
/// manter os dois em sincronia ao adicionar camada nova.
struct FrameSnapshot {
    width: f32,
    height: f32,
    ground_y: f32,
    clock: f32,
    cam: Camera,
    actors: Vec<CharacterState>,
    rigs: Vec<Option<SpriteRig>>,
    fx: FxSystem,
    subtitle: Option<String>,
    scene: SceneParams,
    world: DestructionWorld,
    sky: SkyWorld,
    cosmos: CosmosWorld,
    house: HouseSite,
    vehicle: Vehicle,
    rocket: Rocket,
    physics: PhysicsWorld,
    projectiles: ProjectileWorld,
    environment: EnvironmentWorld,
    ropes: RopeWorld,
    props: PropWorld,
    physics3d: Physics3DWorld,
}

impl FrameSnapshot {
    fn render(&self, pixmap: &mut Pixmap) {
        let mut scene = self.scene;
        scene.rain_intensity *= self.sky.rain_factor() * self.cosmos.air_density();
        if self.cosmos.altitude > 0.45 {
            scene.rain_intensity = 0.0;
        }
        render_frame_with_props(
            pixmap,
            self.width,
            self.height,
            self.ground_y,
            self.clock,
            &self.cam,
            &self.actors,
            &self.rigs,
            &self.fx,
            self.subtitle.as_deref(),
            &scene,
            &self.world,
            &self.sky,
            &self.cosmos,
            &self.house,
            &self.vehicle,
            &self.rocket,
            &self.physics,
            &self.projectiles,
            &self.environment,
            &self.ropes,
            &self.props,
            &self.physics3d,
        );
    }
}

/// Quantos quadros desenhar em paralelo no render MP4 (item 14):
/// núcleos da máquina (teto 8), ou ANIME_RENDER_THREADS. 1 = o
/// caminho sequencial histórico.
fn render_threads() -> usize {
    if let Ok(v) = std::env::var("ANIME_RENDER_THREADS") {
        if let Ok(n) = v.trim().parse::<usize>() {
            return n.clamp(1, 32);
        }
    }
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .clamp(1, 8)
}

/// Áudio montado do episódio + lip-sync + legendas medidas.
struct EpisodeAudio {
    track: AudioTrack,
    lipsync_map: HashMap<String, Vec<(usize, Viseme)>>,
    subtitle_cues: Vec<SubtitleCue>,
}

/// Posição x estimada do ator no instante `t`, integrando os
/// `move_vx` dos eventos (para o pan estéreo acompanhar quem anda;
/// colisões/veículos não entram — é aproximação de mixagem).
fn actor_x_at(script: &EpisodeScript, actor_id: &str, t: f32) -> f32 {
    let mut x = script
        .actors
        .iter()
        .find(|a| a.id == actor_id)
        .map(|a| a.x)
        .unwrap_or(script.width as f32 / 2.0);
    let mut vx = 0.0_f32;
    let mut last = 0.0_f32;
    let mut moves: Vec<(f32, f32)> = script
        .events
        .iter()
        .filter(|e| e.actor == actor_id)
        .filter_map(|e| e.move_vx.map(|v| (e.time, v)))
        .collect();
    moves.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (time, new_vx) in moves {
        if time >= t {
            break;
        }
        x += vx * (time - last);
        last = time;
        vx = new_vx;
    }
    x += vx * (t - last).max(0.0);
    x.clamp(0.0, script.width as f32)
}

/// Migração total para o Kokoro (ordem do Jhonatan, 22/12 06h09):
/// o TTS padrão do motor é o Kokoro pt-BR local (alex/dora/santa,
/// Apache 2.0). Ordem: tts_command do roteiro → ANIME_TTS_COMMAND →
/// Kokoro instalado no caminho padrão → SAPI do Windows (fallback).
/// Piper saiu do caminho padrão (só se o roteiro pedir explicitamente).
pub fn resolve_tts_template(
    script_cmd: Option<&str>,
    env_cmd: Option<&str>,
    kokoro_cmd: Option<&str>,
) -> Option<String> {
    [script_cmd, env_cmd, kokoro_cmd]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|t| !t.is_empty())
        .map(str::to_string)
}

/// Comando do Kokoro se o wrapper existir no caminho padrão.
fn kokoro_default_command() -> Option<String> {
    let home = std::env::var_os("HOME")?;
    let wrapper = Path::new(&home).join("workspace/tools/kokoro-fala.sh");
    if wrapper.is_file() {
        Some(format!("{} {{voice}} {{text}} {{out}}", wrapper.display()))
    } else {
        None
    }
}

/// Voz antiga do Piper num comando Kokoro vira a voz Kokoro do
/// personagem (Kaito alex, Ren santa, feminina dora): roteiro
/// antigo não quebra nem volta para a voz reprovada.
pub fn kokoro_voice_for(template: &str, voice: Option<&str>) -> Option<String> {
    let v = voice?.trim();
    if !template.to_lowercase().contains("kokoro") {
        return Some(v.to_string());
    }
    Some(match v.to_lowercase().as_str() {
        "alex" | "dora" | "santa" => v.to_lowercase(),
        "faber" | "jeff" | "kaito" => "alex".to_string(),
        "cadu" | "edresson" | "ren" => "santa".to_string(),
        "feminina" | "mulher" | "female" => "dora".to_string(),
        _ => "alex".to_string(),
    })
}

/// Monta BGM/SFX/vozes respeitando os campos do episódio. Ordem da voz:
/// wav_path → tts_command/ANIME_TTS_COMMAND → SAPI do Windows → aviso
/// nomeado (nunca silêncio). Item 11: estéreo com pan pela posição do
/// ator, BGM com ducking durante as falas e masterização final.
fn build_episode_audio(
    script: &EpisodeScript,
    voice_profiles: &HashMap<String, TtsVoiceProfile>,
    use_tts: bool,
    temp_dir: &Path,
) -> Result<EpisodeAudio> {
    let fps = script.fps.max(12);
    let mut audio = AudioTrack::new(script.duration, SAMPLE_RATE);
    let mut voice_regions: Vec<(f32, f32)> = Vec::new();
    let mut lipsync_map: HashMap<String, Vec<(usize, Viseme)>> = HashMap::new();
    let mut subtitle_cues: Vec<SubtitleCue> = Vec::new();
    let actor_dsp: HashMap<String, VoiceDsp> = script
        .actors
        .iter()
        .map(|a| (a.id.clone(), a.dsp.clone().unwrap_or_default()))
        .collect();
    let tts_template = resolve_tts_template(
        script.tts_command.as_deref(),
        std::env::var("ANIME_TTS_COMMAND").ok().as_deref(),
        kokoro_default_command().as_deref(),
    );

    for (idx, ev) in script.events.iter().enumerate() {
        if let Some(sfx_kind) = ev.sfx {
            let clip = synth_sfx(sfx_kind, SAMPLE_RATE, 100 + idx as u64 * 17);
            let pan = pan_from_x(
                actor_x_at(script, &ev.actor, ev.time),
                script.width as f32,
                0.8,
            );
            audio.mix_at_pan(ev.time, &clip, script.sfx_volume, pan);
        }

        let voice_samples: Option<Vec<f32>> = if let Some(ref wp) = ev.wav_path {
            match load_wav_mono(Path::new(wp)) {
                Ok((samples, rate)) => Some(resample_linear(&samples, rate, SAMPLE_RATE)),
                Err(e) => {
                    eprintln!(
                        "Aviso: não foi possível carregar a voz do ator '{}' do arquivo '{}': {e:#}",
                        ev.actor, wp
                    );
                    None
                }
            }
        } else if use_tts {
            if let Some(ref text) = ev.say {
                let tts_wav = temp_dir.join(format!("tts_{idx}.wav"));
                let profile = voice_profiles.get(&ev.actor).cloned().unwrap_or_default();
                let synth = if let Some(template) = &tts_template {
                    let mut profile = profile.clone();
                    profile.voice_name = kokoro_voice_for(template, profile.voice_name.as_deref());
                    run_tts_command(template, text, &tts_wav, &profile)
                } else {
                    synthesize_windows_tts_with_voice(text, &tts_wav, &profile)
                };
                match synth {
                    Ok(()) => match load_wav_mono(&tts_wav) {
                        Ok((samples, rate)) => Some(resample_linear(&samples, rate, SAMPLE_RATE)),
                        Err(e) => {
                            eprintln!(
                                "Aviso: TTS do ator '{}' gerou arquivo ilegível '{}': {e:#}",
                                ev.actor,
                                tts_wav.display()
                            );
                            None
                        }
                    },
                    Err(e) => {
                        eprintln!(
                            "Aviso: TTS falhou para o ator '{}' na fala \"{}\": {e:#}. \
                             A fala saiu sem voz (só legenda); instale o Kokoro local \
                             (~/workspace/tools/kokoro-fala.sh) ou configure tts_command/ANIME_TTS_COMMAND.",
                            ev.actor, text
                        );
                        None
                    }
                }
            } else {
                None
            }
        } else {
            None
        };

        let mut voice_duration: Option<f32> = None;
        if let Some(raw_voice) = voice_samples {
            let dsp = actor_dsp.get(&ev.actor).cloned().unwrap_or_default();
            let processed = apply_dsp(&normalize_voice_level(&raw_voice), SAMPLE_RATE, &dsp);
            voice_duration = Some(processed.len() as f32 / SAMPLE_RATE as f32);
            voice_regions.push((ev.time, ev.time + voice_duration.unwrap_or(0.0)));
            let pan = pan_from_x(
                actor_x_at(script, &ev.actor, ev.time),
                script.width as f32,
                0.65,
            );
            audio.mix_at_pan(ev.time, &processed, script.voice_volume, pan);
            let visemes = analyze_lipsync(&processed, SAMPLE_RATE, fps);
            let start_frame = (ev.time * fps as f32) as usize;
            let entry = lipsync_map.entry(ev.actor.clone()).or_default();
            for (fi, v) in visemes.into_iter().enumerate() {
                entry.push((start_frame + fi, v));
            }
        }

        if let Some(ref text) = ev.say {
            let text = text.trim();
            if !text.is_empty() {
                let dur = voice_duration
                    .filter(|d| *d > 0.05)
                    .unwrap_or_else(|| estimate_subtitle_duration(text));
                subtitle_cues.push(SubtitleCue {
                    start: ev.time,
                    end: (ev.time + dur).min(script.duration),
                    text: text.to_string(),
                });
            }
        }
    }

    // BGM por último, com ducking: a música abaixa para 35% durante
    // cada fala e volta suave depois (item 11).
    if script.bgm_enabled {
        let bgm = synth_anime_bgm_with_rain(script.duration, SAMPLE_RATE, 777, script.rain_enabled);
        let envelope = ducking_envelope(audio.len(), SAMPLE_RATE, &voice_regions, 0.35);
        audio.mix_at_envelope(0.0, &bgm, script.bgm_volume, &envelope);
    }
    audio.master();

    Ok(EpisodeAudio {
        track: audio,
        lipsync_map,
        subtitle_cues,
    })
}

pub fn render_episode_mp4(script: &EpisodeScript, output_mp4: &Path, use_tts: bool) -> Result<()> {
    render_episode_mp4_with_progress(
        script,
        output_mp4,
        use_tts,
        &mut |_, _| {},
        &AtomicBool::new(false),
    )
}

/// Render com callback de progresso (frame atual, total) e cancelamento
/// por flag atômica checada a cada frame.
pub fn render_episode_mp4_with_progress(
    script: &EpisodeScript,
    output_mp4: &Path,
    use_tts: bool,
    progress: &mut dyn FnMut(usize, usize),
    cancel: &AtomicBool,
) -> Result<()> {
    let mut sim = EpisodeSimulation::new(script)?;
    for (actor, rig) in sim.script.actors.iter().zip(sim.rigs.iter()) {
        if let Some(rig) = rig {
            for diag in &rig.diagnostics {
                eprintln!("Aviso: sprite do ator '{}': {diag}", actor.id);
            }
        }
    }
    let w = sim.script.width;
    let h = sim.script.height;
    let fps = sim.fps();
    let total_frames = sim.total_frames();

    let temp_dir = output_mp4
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("_anime_tmp");
    std::fs::create_dir_all(&temp_dir)?;
    let audio_path = temp_dir.join("mix.wav");

    let episode_audio = build_episode_audio(&sim.script, &sim.voice_profiles, use_tts, &temp_dir)?;
    episode_audio.track.save_wav(&audio_path)?;
    sim.set_audio_cues(episode_audio.subtitle_cues, episode_audio.lipsync_map);

    let mut ffmpeg = Command::new("ffmpeg")
        .arg("-y")
        .args(["-f", "rawvideo", "-vcodec", "rawvideo"])
        .arg("-s")
        .arg(format!("{w}x{h}"))
        .args(["-pix_fmt", "rgba", "-r"])
        .arg(fps.to_string())
        .args(["-i", "-", "-i"])
        .arg(&audio_path)
        .args([
            "-c:v",
            "libx264",
            "-preset",
            "fast",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ])
        .arg(output_mp4)
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("Falha ao iniciar o FFmpeg. Verifique se o ffmpeg está no PATH.")?;

    let mut stderr_pipe = ffmpeg
        .stderr
        .take()
        .context("Falha ao abrir o stderr do FFmpeg")?;
    let stderr_thread = std::thread::spawn(move || {
        let mut buf = String::new();
        let _ = stderr_pipe.read_to_string(&mut buf);
        buf
    });

    let mut stdin = ffmpeg
        .stdin
        .take()
        .context("Falha ao abrir o stdin do FFmpeg")?;
    let mut write_error: Option<std::io::Error> = None;
    // Perfil opcional (item 14): ANIME_PROFILE=1 imprime no stderr o
    // tempo de simulação, desenho e escrita por quadro, sem mudar nada.
    let profile = std::env::var_os("ANIME_PROFILE").is_some();
    let (mut t_tick, mut t_draw, mut t_write) = (
        std::time::Duration::ZERO,
        std::time::Duration::ZERO,
        std::time::Duration::ZERO,
    );
    let mut cancelled = false;

    // Desenho paralelo de quadros (item 14): a simulação avança em
    // sequência fotografando cada quadro; os desenhos do lote rodam
    // ao mesmo tempo (um por núcleo) e a escrita para o FFmpeg segue
    // em ordem. Mesmo código de desenho = pixel idêntico ao caminho
    // sequencial (ANIME_RENDER_THREADS=1 volta a ele).
    let threads = render_threads().min(total_frames.max(1));
    let mut pixmaps: Vec<Pixmap> = Vec::with_capacity(threads);
    for _ in 0..threads {
        pixmaps.push(Pixmap::new(w, h).context("Failed to allocate pixmap")?);
    }
    let mut frame = 0usize;
    'lotes: while frame < total_frames {
        let batch = threads.min(total_frames - frame);
        let t0 = std::time::Instant::now();
        let mut snapshots = Vec::with_capacity(batch);
        for _ in 0..batch {
            if cancel.load(Ordering::Relaxed) {
                cancelled = true;
                break 'lotes;
            }
            sim.tick_frame();
            snapshots.push(sim.snapshot());
        }
        let t1 = std::time::Instant::now();
        if batch == 1 {
            snapshots[0].render(&mut pixmaps[0]);
        } else {
            std::thread::scope(|scope| {
                for (snap, pixmap) in snapshots.iter().zip(pixmaps.iter_mut()) {
                    scope.spawn(move || snap.render(pixmap));
                }
            });
        }
        let t2 = std::time::Instant::now();
        if profile {
            t_tick += t1 - t0;
            t_draw += t2 - t1;
        }
        for pixmap in pixmaps.iter().take(batch) {
            if let Err(e) = stdin.write_all(pixmap.data()) {
                write_error = Some(e);
                break 'lotes;
            }
            frame += 1;
            progress(frame, total_frames);
        }
        if profile {
            t_write += t2.elapsed();
        }
    }

    drop(stdin);
    if profile && total_frames > 0 {
        let n = total_frames as f64;
        eprintln!(
            "perfil: {} quadros | simulação+foto {:.2} ms/quadro | desenho (parede, {} núcleos) {:.2} ms/quadro | escrita p/ ffmpeg {:.2} ms/quadro",
            total_frames,
            t_tick.as_secs_f64() * 1000.0 / n,
            threads,
            t_draw.as_secs_f64() * 1000.0 / n,
            t_write.as_secs_f64() * 1000.0 / n,
        );
    }
    let status = ffmpeg.wait()?;
    let ffmpeg_stderr = stderr_thread.join().unwrap_or_default();
    let _ = std::fs::remove_dir_all(&temp_dir);
    if cancelled {
        anyhow::bail!("Renderização cancelada pelo usuário");
    }
    if !status.success() {
        let tail: String = ffmpeg_stderr
            .lines()
            .rev()
            .take(12)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n");
        anyhow::bail!("FFmpeg falhou com status {status}. Diagnóstico:\n{tail}");
    }
    if let Some(e) = write_error {
        return Err(e).context("Falha ao enviar frames para o FFmpeg");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_kokoro_e_o_tts_padrao_e_voz_antiga_vira_kokoro() {
        // Sem roteiro/env: cai no Kokoro instalado.
        assert_eq!(
            resolve_tts_template(None, None, Some("kokoro-fala.sh {voice} {text} {out}"))
                .as_deref(),
            Some("kokoro-fala.sh {voice} {text} {out}")
        );
        // Roteiro manda mais que env e Kokoro; vazio é ignorado.
        assert_eq!(
            resolve_tts_template(Some("  "), Some("env {text}"), Some("kokoro")).as_deref(),
            Some("env {text}")
        );
        assert_eq!(resolve_tts_template(None, None, None), None);
        // Vozes do Piper viram Kokoro; voz Kokoro fica; outro comando não mexe.
        let k = "/home/x/workspace/tools/kokoro-fala.sh {voice} {text} {out}";
        assert_eq!(kokoro_voice_for(k, Some("faber")).as_deref(), Some("alex"));
        assert_eq!(kokoro_voice_for(k, Some("cadu")).as_deref(), Some("santa"));
        assert_eq!(kokoro_voice_for(k, Some("dora")).as_deref(), Some("dora"));
        assert_eq!(
            kokoro_voice_for("piper {voice}", Some("faber")).as_deref(),
            Some("faber")
        );
    }

    #[test]
    fn test_demo_script_serialization() {
        let demo = EpisodeScript::demo();
        let json = serde_json::to_string_pretty(&demo).unwrap();
        let parsed: EpisodeScript = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.actors.len(), 2);
        assert!(parsed.events.len() >= 5);
    }
    #[test]
    fn test_validate_rejects_unknown_actor_and_odd_dimensions() {
        let mut script = EpisodeScript::demo();
        assert!(script.validate().is_ok());

        script.events[0].actor = "fantasma".to_string();
        let err = script.validate().unwrap_err().to_string();
        assert!(err.contains("ator inexistente"), "erro inesperado: {err}");

        let mut script = EpisodeScript::demo();
        script.width = 1279;
        let err = script.validate().unwrap_err().to_string();
        assert!(err.contains("largura"), "erro inesperado: {err}");

        let mut script = EpisodeScript::demo();
        script.actors[1].id = script.actors[0].id.clone();
        assert!(script
            .validate()
            .unwrap_err()
            .to_string()
            .contains("duplicado"));

        let mut script = EpisodeScript::demo();
        script.events[0].time = script.duration;
        assert!(script.validate().is_err());
    }

    #[test]
    fn test_active_subtitle_picks_most_recent_speech() {
        let cues = vec![
            SubtitleCue {
                start: 0.1,
                end: 3.0,
                text: "primeira".to_string(),
            },
            SubtitleCue {
                start: 2.3,
                end: 3.5,
                text: "segunda".to_string(),
            },
        ];
        assert_eq!(active_subtitle(&cues, 0.05), None);
        assert_eq!(active_subtitle(&cues, 1.0), Some("primeira"));
        // Sobreposição: vale a fala mais recente.
        assert_eq!(active_subtitle(&cues, 2.5), Some("segunda"));
        assert_eq!(active_subtitle(&cues, 3.6), None);
        assert!(estimate_subtitle_duration("Oi!") >= 1.2);
        assert!(estimate_subtitle_duration(&"a".repeat(200)) <= 4.5);
    }
    #[test]
    fn test_resolve_presets_fills_actor_event_and_scenario() {
        let dir =
            std::env::temp_dir().join(format!("anime-render-preset-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("characters_100k.json"),
            r##"[{"id":"c000001","n":"Hina Sato","hs":0.85,"hc":"#8b0000","oc":"#e6b800","voice_id":"v000001"}]"##,
        )
        .unwrap();
        std::fs::write(
            dir.join("voices_100k.json"),
            r#"[{"id":"v000001","ev":"pt-BR-AntonioNeural","rt":-21,"pt":-29}]"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("animations_100k.json"),
            r#"[{"id":"a000002","act":"Run","d":0.5,"sp":2.0,"kb":0}]"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("scenarios_100k.json"),
            r#"[{"id":"s000001","b":"Dojo","t":"Noite","w":"Tempestade","fog":0.4,"gy":0.82}]"#,
        )
        .unwrap();

        let json = format!(
            r#"{{"title":"Teste","width":1280,"height":720,"fps":24,"duration":4.0,
            "catalog_dir":"{}","scenario_preset":"s000001",
            "actors":[{{"id":"hina","x":300.0,"facing":1.0,"character_preset":"c000001","hair_color":[1,2,3]}}],
            "events":[{{"time":0.5,"actor":"hina","animation_preset":"a000002"}}]}}"#,
            dir.display()
        );
        let script: EpisodeScript = serde_json::from_str(&json).unwrap();
        script.validate().unwrap();
        let ResolvedEpisode {
            script: resolved,
            scene,
            ground_ratio,
            ..
        } = resolve_presets(&script).unwrap();
        let actor = &resolved.actors[0];
        assert_eq!(actor.name.as_deref(), Some("Hina Sato"));
        assert_eq!(actor.height_scale, Some(0.85));
        // Campo explícito vence o preset.
        assert_eq!(actor.hair_color, Some([1, 2, 3]));
        assert_eq!(actor.primary_color, Some([0xe6, 0xb8, 0x00]));
        // DSP veio da voz travada do personagem (pt=-29 -> 0.71).
        assert!((actor.dsp.as_ref().unwrap().pitch_ratio - 0.71).abs() < 0.001);
        let ev = &resolved.events[0];
        assert_eq!(ev.action, Some(Action::Run));
        // move_vx derivado: 240 * speed_mult 2.0 * facing 1.
        assert_eq!(ev.move_vx, Some(480.0));
        assert_eq!(scene.rain_intensity, 1.6);
        assert!(scene.sky_top.is_some());
        assert_eq!(ground_ratio, 0.82);

        // Preset inexistente falha com erro nomeado antes de renderizar.
        let mut bad = script.clone();
        bad.actors[0].character_preset = Some("c999999".to_string());
        let err = resolve_presets(&bad).unwrap_err().to_string();
        assert!(err.contains("c999999"), "erro inesperado: {err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_root_episode_scripts_stay_valid() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for name in [
            "demo_episode.json",
            "episodio_4_vozes.json",
            "batalha_final.json",
            "torneio_eclipse.json",
            "saga_infinita.json",
            "colapso_urbano.json",
        ] {
            let script = EpisodeScript::load(&root.join(name))
                .unwrap_or_else(|e| panic!("{name} deveria carregar e validar: {e:#}"));
            assert!(!script.actors.is_empty(), "{name} sem atores");
        }
    }

    #[test]
    fn test_duplicate_voice_rejected_unless_allowed() {
        // Mesmo voice_preset nos dois atores: erro nomeado.
        let mut script = EpisodeScript::demo();
        script.actors[0].voice_preset = Some("v000001".to_string());
        script.actors[1].voice_preset = Some("v000001".to_string());
        let err = script.validate().unwrap_err().to_string();
        assert!(err.contains("mesma voz"), "erro inesperado: {err}");
        assert!(err.contains("allow_voice_reuse"), "erro inesperado: {err}");
        // Com allow_voice_reuse passa.
        script.allow_voice_reuse = true;
        assert!(script.validate().is_ok());

        // Mesmo wav_path nos eventos dos dois atores também é reuso.
        let mut script = EpisodeScript::demo();
        script.events[0].wav_path = Some("voices/kaito.wav".to_string());
        script.events[2].wav_path = Some("voices/kaito.wav".to_string());
        assert!(script
            .validate()
            .unwrap_err()
            .to_string()
            .contains("mesma voz"));

        // Vozes distintas (demo original) continua válido.
        assert!(EpisodeScript::demo().validate().is_ok());
    }

    #[test]
    fn test_snapshot_paralelo_desenha_pixel_identico() {
        // Item 14: o quadro fotografado para desenho paralelo tem
        // que sair bit a bit igual ao desenho direto da simulação,
        // inclusive com legenda e sistemas vivos no meio da cena.
        let mut script = EpisodeScript::demo();
        script.duration = 6.0;
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        for _ in 0..90 {
            sim.tick_frame();
        }
        let mut direct = Pixmap::new(script.width, script.height).unwrap();
        sim.render_to(&mut direct);
        let mut via_snapshot = Pixmap::new(script.width, script.height).unwrap();
        sim.snapshot().render(&mut via_snapshot);
        assert_eq!(direct.data(), via_snapshot.data());
        assert!((1..=32).contains(&render_threads()));
    }

    #[test]
    fn test_simulation_seek_applies_events_and_rewinds() {
        let script = EpisodeScript::demo();
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        assert_eq!(sim.subtitle(), None);
        // Seek para depois da fala do Ren (2,3s): ação e legenda aplicadas.
        sim.seek(2.4);
        let ren = sim.actors().iter().find(|a| a.config.id == "ren").unwrap();
        assert_eq!(ren.action, Action::Walk);
        assert_eq!(sim.subtitle(), Some("Nada mal!"));
        // Seek para trás volta ao estado inicial coerente.
        sim.seek(0.0);
        let ren = sim.actors().iter().find(|a| a.config.id == "ren").unwrap();
        assert_eq!(ren.action, Action::Idle);
        assert_eq!(sim.subtitle(), None);
        assert!((ren.pos.x - 980.0).abs() < 1.0);
        // Determinismo: seek direto x seek em passos dá o mesmo estado.
        let mut sim2 = EpisodeSimulation::new(&script).unwrap();
        sim2.step(1.0);
        sim2.step(1.4);
        sim.seek(2.4);
        for (a, b) in sim.actors().iter().zip(sim2.actors().iter()) {
            assert!((a.pos.x - b.pos.x).abs() < 0.01);
            assert_eq!(a.action, b.action);
        }
        // Escala do preview: chão e posições nas coordenadas 640x360.
        let mut preview = EpisodeSimulation::new_scaled(&script, 0.5).unwrap();
        assert_eq!(preview.width(), 640.0);
        assert_eq!(preview.height(), 360.0);
        assert!((preview.ground_y() - 288.0).abs() < 0.01);
        preview.seek(0.0);
        for a in preview.actors() {
            assert!(a.pos.y <= 360.0, "ator fora do preview: y={}", a.pos.y);
            assert!(a.pos.x <= 640.0, "ator fora do preview: x={}", a.pos.x);
        }
    }

    #[test]
    fn test_profundidade_do_roteiro_move_o_plano() {
        let mut script = EpisodeScript::demo();
        script.actors[0].depth = Some(0.1);
        script.events[0].depth = Some(0.95);
        script.duration = 6.0;
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        let kaito = sim
            .actors()
            .iter()
            .find(|a| a.config.id == "kaito")
            .unwrap();
        assert!(
            (kaito.depth - 0.1).abs() < 0.01,
            "nasce no fundo: {}",
            kaito.depth
        );
        sim.seek(3.0);
        let kaito = sim
            .actors()
            .iter()
            .find(|a| a.config.id == "kaito")
            .unwrap();
        assert!(kaito.depth > 0.85, "andou para a frente: {}", kaito.depth);
        assert!(
            kaito.pos.y > sim.ground_y() + 20.0,
            "frente pisa mais baixo: {} x {}",
            kaito.pos.y,
            sim.ground_y()
        );
        // Seek para trás desfaz a troca de plano.
        sim.seek(0.0);
        let kaito = sim
            .actors()
            .iter()
            .find(|a| a.config.id == "kaito")
            .unwrap();
        assert!(kaito.depth < 0.2, "seek desfaz: {}", kaito.depth);
        // Depth fora de 0..1 é erro nomeado.
        let mut bad = EpisodeScript::demo();
        bad.actors[0].depth = Some(1.5);
        assert!(bad.validate().unwrap_err().to_string().contains("depth"));
    }

    #[test]
    fn test_bgm_disabled_changes_mix_energy() {
        let dir =
            std::env::temp_dir().join(format!("anime-render-bgm-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let energy = |track: &AudioTrack| track.energy();

        let mut script = EpisodeScript::demo();
        script.events.clear();
        let profiles = HashMap::new();
        let with_bgm = build_episode_audio(&script, &profiles, false, &dir).unwrap();
        script.bgm_enabled = false;
        let without_bgm = build_episode_audio(&script, &profiles, false, &dir).unwrap();
        assert!(energy(&with_bgm.track) > 0.0);
        assert_eq!(energy(&without_bgm.track), 0.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_actor_x_at_integrates_move_vx_for_pan() {
        let mut script = EpisodeScript::demo();
        script.actors[0].x = 200.0;
        let ev = |time: f32, vx: f32| ScriptEvent {
            time,
            actor: "kaito".to_string(),
            action: None,
            animation_preset: None,
            move_vx: Some(vx),
            move_vy: None,
            say: None,
            wav_path: None,
            sfx: None,
            speed_lines: None,
            impact_flash: None,
            camera: None,
            destruction: None,
            sky: None,
            cosmos: None,
            construction: None,
            vehicle: None,
            rocket: None,
            health: None,
            physics: None,
            projectile: None,
            environment: None,
            rope: None,
            prop: None,
            depth: None,
            camera_orbit: None,
        };
        script.events = vec![ev(1.0, 300.0), ev(3.0, 0.0)];
        assert_eq!(actor_x_at(&script, "kaito", 0.5), 200.0);
        assert_eq!(actor_x_at(&script, "kaito", 2.0), 500.0);
        assert_eq!(actor_x_at(&script, "kaito", 9.0), 800.0);
        // Ator desconhecido: centro do quadro (pan neutro).
        assert_eq!(
            actor_x_at(&script, "ninguem", 1.0),
            script.width as f32 / 2.0
        );
    }

    #[test]
    fn test_actor_collision_no_crossing_and_wall_bounce() {
        // Dois atores correndo um contra o outro: não atravessam,
        // mantêm a separação mínima e quicam um no outro.
        let mut script = EpisodeScript::demo();
        script.duration = 3.0;
        script.actors[0].x = 500.0;
        script.actors[1].x = 780.0;
        script.events = vec![
            ScriptEvent {
                time: 0.0,
                actor: "kaito".to_string(),
                action: Some(Action::Run),
                animation_preset: None,
                move_vx: Some(320.0),
                move_vy: None,
                say: None,
                wav_path: None,
                sfx: None,
                speed_lines: None,
                impact_flash: None,
                camera: None,
                destruction: None,
                sky: None,
                cosmos: None,
                construction: None,
                vehicle: None,
                rocket: None,
                health: None,
                physics: None,
                projectile: None,
                environment: None,
                rope: None,
                prop: None,
                depth: None,
                camera_orbit: None,
            },
            ScriptEvent {
                time: 0.0,
                actor: "ren".to_string(),
                action: Some(Action::Run),
                animation_preset: None,
                move_vx: Some(-320.0),
                move_vy: None,
                say: None,
                wav_path: None,
                sfx: None,
                speed_lines: None,
                impact_flash: None,
                camera: None,
                destruction: None,
                sky: None,
                cosmos: None,
                construction: None,
                vehicle: None,
                rocket: None,
                health: None,
                physics: None,
                projectile: None,
                environment: None,
                rope: None,
                prop: None,
                depth: None,
                camera_orbit: None,
            },
        ];
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        let mut min_sep = f32::MAX;
        for _ in 0..72 {
            sim.step(1.0 / 24.0);
            let (a, b) = (&sim.actors()[0], &sim.actors()[1]);
            assert!(
                a.pos.x < b.pos.x,
                "atores atravessaram: {} x {}",
                a.pos.x,
                b.pos.x
            );
            min_sep = min_sep.min(b.pos.x - a.pos.x);
        }
        assert!(min_sep >= 95.0, "separacao minima violada: {min_sep}");
        let (a, b) = (&sim.actors()[0], &sim.actors()[1]);
        assert!(
            a.vel.x < 0.0 && b.vel.x > 0.0,
            "sem quique: {} x {}",
            a.vel.x,
            b.vel.x
        );

        // Parede: chega correndo, quica amortecido e nunca sai da tela.
        let mut script = EpisodeScript::demo();
        script.duration = 2.0;
        script.actors[0].x = 1120.0;
        script.actors[1].x = 300.0;
        script.events = vec![ScriptEvent {
            time: 0.0,
            actor: "kaito".to_string(),
            action: Some(Action::Run),
            animation_preset: None,
            move_vx: Some(420.0),
            move_vy: None,
            say: None,
            wav_path: None,
            sfx: None,
            speed_lines: None,
            impact_flash: None,
            camera: None,
            destruction: None,
            sky: None,
            cosmos: None,
            construction: None,
            vehicle: None,
            rocket: None,
            health: None,
            physics: None,
            projectile: None,
            environment: None,
            rope: None,
            prop: None,
            depth: None,
            camera_orbit: None,
        }];
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        let mut bounced = false;
        for _ in 0..48 {
            sim.step(1.0 / 24.0);
            let a = &sim.actors()[0];
            assert!(a.pos.x <= 1280.0 - 42.0 + 0.01, "saiu da tela: {}", a.pos.x);
            if a.vel.x < -50.0 {
                bounced = true;
            }
        }
        assert!(bounced, "nao quicou na parede");
    }

    #[test]
    fn test_jump_over_actor_passes_without_collision() {
        // Pular por cima do outro ator atravessa (sem colisão no ar).
        let mut script = EpisodeScript::demo();
        script.duration = 2.5;
        script.actors[0].x = 500.0;
        script.actors[1].x = 700.0;
        script.events = vec![ScriptEvent {
            time: 0.0,
            actor: "kaito".to_string(),
            action: Some(Action::Jump),
            animation_preset: None,
            move_vx: Some(300.0),
            move_vy: None,
            say: None,
            wav_path: None,
            sfx: None,
            speed_lines: None,
            impact_flash: None,
            camera: None,
            destruction: None,
            sky: None,
            cosmos: None,
            construction: None,
            vehicle: None,
            rocket: None,
            health: None,
            physics: None,
            projectile: None,
            environment: None,
            rope: None,
            prop: None,
            depth: None,
            camera_orbit: None,
        }];
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        let mut crossed_airborne = false;
        for _ in 0..60 {
            sim.step(1.0 / 24.0);
            let (a, b) = (&sim.actors()[0], &sim.actors()[1]);
            if !a.grounded && a.pos.x > b.pos.x {
                crossed_airborne = true;
            }
        }
        assert!(crossed_airborne, "pulo nao passou por cima do outro ator");
    }

    fn ev(
        time: f32,
        actor: &str,
        action: Action,
        vx: f32,
        camera: Option<CameraMode>,
    ) -> ScriptEvent {
        ScriptEvent {
            time,
            actor: actor.to_string(),
            action: Some(action),
            animation_preset: None,
            move_vx: Some(vx),
            move_vy: None,
            say: None,
            wav_path: None,
            sfx: None,
            speed_lines: None,
            impact_flash: None,
            camera,
            destruction: None,
            sky: None,
            cosmos: None,
            construction: None,
            vehicle: None,
            rocket: None,
            health: None,
            physics: None,
            projectile: None,
            environment: None,
            rope: None,
            prop: None,
            depth: None,
            camera_orbit: None,
        }
    }

    #[test]
    fn test_camera_segue_ator_e_wide_faz_pan() {
        // CloseUp: o foco acompanha o ator correndo (antes congelava
        // na posição do evento) e o zoom sobe.
        let mut script = EpisodeScript::demo();
        script.duration = 3.0;
        script.actors[0].x = 300.0;
        script.actors[1].x = 1100.0;
        script.events = vec![ev(
            0.0,
            "kaito",
            Action::Run,
            300.0,
            Some(CameraMode::CloseUp),
        )];
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        sim.seek(1.5);
        let kaito_x = sim.actors()[0].pos.x;
        assert!(kaito_x > 650.0, "ator não correu: {kaito_x}");
        assert!(
            (sim.camera().focus.x - kaito_x).abs() < 90.0,
            "foco não seguiu: foco={} ator={kaito_x}",
            sim.camera().focus.x
        );
        assert!(
            sim.camera().zoom > 1.4,
            "zoom closeup: {}",
            sim.camera().zoom
        );

        // Wide: grupo deslocado para a direita gera pan positivo
        // (parallax anda) sem sair do limite.
        let mut script = EpisodeScript::demo();
        script.duration = 3.0;
        script.actors[0].x = 950.0;
        script.actors[1].x = 1150.0;
        script.events = vec![ev(0.0, "kaito", Action::Idle, 0.0, Some(CameraMode::Wide))];
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        sim.seek(1.5);
        assert!(sim.camera().pos.x > 60.0, "sem pan: {}", sim.camera().pos.x);
        assert!(sim.camera().pos.x <= 150.0);
        assert!((sim.camera().zoom - 1.0).abs() < 0.05);
    }

    #[test]
    fn test_vento_do_cenario_deflete_capa_e_cabelo() {
        // Sem preset: brisa padrão já injeta vento nos atores e a
        // capa/cabelo terminam fora do corpo e acima do chão.
        let mut script = EpisodeScript::demo();
        script.duration = 3.0;
        script.events = vec![ev(0.0, "kaito", Action::Idle, 0.0, None)];
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        sim.seek(2.5);
        let a = &sim.actors()[0];
        assert!(
            a.scene_wind.x < 0.0,
            "vento não injetado: {:?}",
            a.scene_wind
        );
        for n in a.cape_chain.nodes.iter().chain(a.hair_chain.nodes.iter()) {
            assert!(n.pos.y <= a.ground_y + 0.5, "nó sob o chão: {:?}", n.pos);
        }
        // Ponta da capa desviada para trás (vento + facing).
        let tip = a.cape_chain.nodes.last().unwrap().pos;
        assert!(
            tip.x < a.pos.x - 10.0,
            "capa não desviou: tip={tip:?} pos={:?}",
            a.pos
        );
    }
    #[test]
    fn test_evento_sky_dissipa_nuvem_para_chuva_e_seek_reconstroi() {
        let mut script = EpisodeScript::demo();
        script.duration = 6.0;
        // Dissipar mirando a nuvem de tempestade perto de x=358,y=216
        // e depois a outra (x~1050,y~144): a chuva tem que parar.
        let mut e1 = ev(1.0, "kaito", Action::PowerUp, 0.0, Some(CameraMode::Wide));
        e1.sky = Some(ScriptSky {
            kind: SkyKind::DissipateCloud,
            x: Some(360.0),
            y: Some(215.0),
            radius: 300.0,
            force: 3.0,
        });
        let mut e2 = ev(2.5, "ren", Action::PowerUp, 0.0, Some(CameraMode::Wide));
        e2.sky = Some(ScriptSky {
            kind: SkyKind::DissipateCloud,
            x: Some(1050.0),
            y: Some(145.0),
            radius: 320.0,
            force: 3.2,
        });
        script.events = vec![e1, e2];
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        assert!((sim.sky().integrity() - 1.0).abs() < 1e-6);
        assert!((sim.sky().rain_factor() - 1.0).abs() < 1e-6);
        sim.seek(3.2);
        assert!(
            sim.sky().integrity() < 0.85,
            "nuvens não dissiparam: {}",
            sim.sky().integrity()
        );
        assert!(
            sim.sky().rain_factor() < 0.4,
            "chuva não parou: {}",
            sim.sky().rain_factor()
        );
        // Vapor/faíscas do golpe ainda vivos logo depois do evento.
        assert!(!sim.fx().particles.is_empty(), "sem partículas do céu");
        // Seek para trás reconstrói o céu inteiro.
        sim.seek(0.5);
        assert!((sim.sky().integrity() - 1.0).abs() < 1e-6);
        assert!((sim.sky().rain_factor() - 1.0).abs() < 1e-6);
        // Sky inválido é erro nomeado, não panic.
        let mut bad = EpisodeScript::demo();
        let mut e = ev(0.5, "kaito", Action::Idle, 0.0, None);
        e.sky = Some(ScriptSky {
            kind: SkyKind::Lightning,
            x: None,
            y: None,
            radius: -5.0,
            force: 2.0,
        });
        bad.events = vec![e];
        assert!(EpisodeSimulation::new(&bad).is_err());
    }

    #[test]
    fn test_evento_destruction_derruba_e_seek_reconstroi() {
        let mut script = EpisodeScript::demo();
        script.duration = 6.0;
        let mut boom = ev(1.0, "kaito", Action::PowerUp, 0.0, Some(CameraMode::Wide));
        boom.destruction = Some(ScriptDestruction {
            kind: DestructionKind::Explosion,
            x: Some(640.0),
            y: Some(520.0),
            radius: 380.0,
            force: 3.4,
        });
        script.events = vec![boom];
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        let standing_before = sim.destruction().standing_buildings();
        assert!((sim.destruction().city_integrity() - 1.0).abs() < 1e-6);
        sim.seek(3.5);
        assert!(
            sim.destruction().standing_buildings() < standing_before,
            "explosão não derrubou prédio"
        );
        assert!(!sim.destruction().debris.is_empty(), "sem escombros");
        assert!(!sim.destruction().craters.is_empty(), "sem cratera");
        assert!(sim.destruction().city_integrity() < 0.92);
        // Seek para trás reconstrói a cidade intacta (determinístico).
        sim.seek(0.5);
        assert_eq!(sim.destruction().standing_buildings(), standing_before);
        assert!((sim.destruction().city_integrity() - 1.0).abs() < 1e-6);
        assert!(sim.destruction().debris.is_empty());
        // E para frente de novo, desaba igual.
        sim.seek(3.5);
        assert!(sim.destruction().standing_buildings() < standing_before);
    }

    #[test]
    fn test_golpe_danifica_cenario_e_destruction_invalida() {
        // Chutes repetidos no mesmo lugar danificam a cidade.
        let mut script = EpisodeScript::demo();
        script.duration = 4.0;
        script.actors[0].x = 620.0;
        script.actors[1].x = 1150.0;
        script.events = (0..4)
            .map(|i| ev(i as f32 * 0.8, "kaito", Action::Kick, 0.0, None))
            .collect();
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        sim.seek(3.6);
        assert!(
            sim.destruction().city_integrity() < 1.0,
            "chute não danificou o cenário"
        );
        // Raio/força inválidos: erro nomeado na validação.
        let mut bad = EpisodeScript::demo();
        let mut e = ev(0.5, "kaito", Action::Idle, 0.0, None);
        e.destruction = Some(ScriptDestruction {
            kind: DestructionKind::Blast,
            x: None,
            y: None,
            radius: -10.0,
            force: 2.0,
        });
        bad.events = vec![e];
        let err = bad.validate().unwrap_err().to_string();
        assert!(err.contains("destruição"), "erro sem nome: {err}");
    }

    #[test]
    fn test_presets_buildings_e_destruction_physics() {
        let dir = std::env::temp_dir().join(format!(
            "anime-render-destruction-test-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("buildings_100k.json"),
            r#"[{"id":"bd000010","t":"Muro","h":20,"w":18}]"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("destruction_physics_100k.json"),
            r#"[{"id":"dp000010","t":"PredioDesabando","f":110,"deb":20,"sh":0.3}]"#,
        )
        .unwrap();
        let mut script = EpisodeScript::demo();
        script.catalog_dir = Some(dir.to_string_lossy().to_string());
        script.building_preset = Some("bd000010".to_string());
        script.destruction_preset = Some("dp000010".to_string());
        let sim = EpisodeSimulation::new(&script).unwrap();
        let params = sim.destruction().params;
        assert!(
            (params.building_height_scale - 20.0 / 30.0).abs() < 0.01,
            "{params:?}"
        );
        assert!(
            (params.force_scale - 110.0 / 115.0).abs() < 0.01,
            "{params:?}"
        );
        assert!((params.shake_scale - 0.3).abs() < 0.01, "{params:?}");
        // Preset inexistente: erro nomeado, não cidade silenciosa.
        script.building_preset = Some("bd999999".to_string());
        assert!(EpisodeSimulation::new(&script).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_evento_cosmos_lanca_quebra_lua_e_seek_reconstroi() {
        let mut script = EpisodeScript::demo();
        script.duration = 16.0;
        let mut launch = ev(0.2, "kaito", Action::PowerUp, 0.0, Some(CameraMode::Wide));
        launch.cosmos = Some(ScriptCosmos {
            kind: CosmosKind::LaunchToSpace,
            force: 3.2,
        });
        let mut meteors = ev(7.0, "ren", Action::Idle, 0.0, None);
        meteors.cosmos = Some(ScriptCosmos {
            kind: CosmosKind::MeteorShower,
            force: 2.0,
        });
        let mut crack = ev(9.0, "kaito", Action::Punch, 0.0, None);
        crack.cosmos = Some(ScriptCosmos {
            kind: CosmosKind::DestroyMoon,
            force: 1.1,
        });
        let mut break_moon = ev(11.5, "ren", Action::Kick, 0.0, None);
        break_moon.cosmos = Some(ScriptCosmos {
            kind: CosmosKind::DestroyMoon,
            force: 2.4,
        });
        script.events = vec![launch, meteors, crack, break_moon];
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        sim.seek(6.5);
        assert!(
            sim.cosmos().altitude > 0.75,
            "não subiu: {}",
            sim.cosmos().altitude
        );
        assert!(sim.cosmos().gravity_factor() < 0.2);
        // Atores flutuando dentro do quadro, sem chão.
        for a in sim.actors() {
            assert!(!a.grounded);
            assert!(
                a.pos.y > 120.0 && a.pos.y < 680.0,
                "ator fora do quadro: {:?}",
                a.pos
            );
            assert!(
                a.gravity_scale < 0.2,
                "gravidade do ator: {}",
                a.gravity_scale
            );
        }
        sim.seek(10.0);
        assert!(sim.cosmos().moon_integrity < 0.65, "Lua não rachou");
        assert!(!sim.cosmos().fragments.is_empty());
        sim.seek(13.0);
        assert_eq!(sim.cosmos().moon_integrity, 0.0, "Lua não quebrou");
        assert!(sim.cosmos().fragments.len() >= 15);
        // Seek para trás: rua de novo, Lua inteira (determinístico).
        sim.seek(0.1);
        assert!(sim.cosmos().altitude < 0.05);
        assert_eq!(sim.cosmos().moon_integrity, 1.0);
        assert!(sim.cosmos().fragments.is_empty());
        // Força inválida: erro nomeado.
        let mut bad = EpisodeScript::demo();
        let mut e = ev(0.5, "kaito", Action::Idle, 0.0, None);
        e.cosmos = Some(ScriptCosmos {
            kind: CosmosKind::DestroyMoon,
            force: -1.0,
        });
        bad.events = vec![e];
        let err = bad.validate().unwrap_err().to_string();
        assert!(err.contains("cósmico"), "erro sem nome: {err}");
    }

    #[test]
    fn test_evento_supernova_explode_sol_empurra_e_seek_reconstroi() {
        let mut script = EpisodeScript::demo();
        script.duration = 20.0;
        let mut launch = ev(0.2, "kaito", Action::PowerUp, 0.0, Some(CameraMode::Wide));
        launch.cosmos = Some(ScriptCosmos {
            kind: CosmosKind::LaunchToSpace,
            force: 3.2,
        });
        let mut hit = ev(8.0, "kaito", Action::Punch, 0.0, None);
        hit.cosmos = Some(ScriptCosmos {
            kind: CosmosKind::DestroySun,
            force: 1.2,
        });
        let mut nova = ev(11.0, "ren", Action::Kick, 0.0, None);
        nova.cosmos = Some(ScriptCosmos {
            kind: CosmosKind::Supernova,
            force: 1.0,
        });
        let mut back = ev(14.0, "kaito", Action::Idle, 0.0, None);
        back.cosmos = Some(ScriptCosmos {
            kind: CosmosKind::ReturnToEarth,
            force: 2.4,
        });
        script.events = vec![launch, hit, nova, back];
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        sim.seek(9.5);
        assert!(
            sim.cosmos().sun_integrity < 0.75 && sim.cosmos().sun_integrity > 0.4,
            "Sol devia estar ferido, não morto: {}",
            sim.cosmos().sun_integrity
        );
        assert!(!sim.cosmos().sun_fragments.is_empty());
        sim.seek(13.5);
        assert_eq!(
            sim.cosmos().sun_integrity,
            0.0,
            "supernova não explodiu o Sol"
        );
        assert!(sim.cosmos().supernova_age.is_some());
        assert!(sim.cosmos().shockwave_radius > 400.0);
        assert!(sim.cosmos().light_factor() < 0.35, "luz devia desabar");
        // De volta à Terra: noite permanente sem Sol.
        sim.seek(19.5);
        assert!(
            sim.cosmos().altitude < 0.35,
            "não desceu: {}",
            sim.cosmos().altitude
        );
        assert!(
            sim.cosmos().darkness() > 0.5,
            "Terra sem Sol clara: {}",
            sim.cosmos().darkness()
        );
        // Seek para trás reconstrói o Sol inteiro.
        sim.seek(0.1);
        assert_eq!(sim.cosmos().sun_integrity, 1.0);
        assert!(sim.cosmos().supernova_age.is_none());
        assert!(sim.cosmos().sun_fragments.is_empty());
    }

    #[test]
    fn test_evento_reignite_sun_conserta_o_ceu_e_seek_reconstroi() {
        let mut script = EpisodeScript::demo();
        script.duration = 30.0;
        let mut launch = ev(0.2, "kaito", Action::PowerUp, 0.0, Some(CameraMode::Wide));
        launch.cosmos = Some(ScriptCosmos {
            kind: CosmosKind::LaunchToSpace,
            force: 3.2,
        });
        let mut nova = ev(8.0, "ren", Action::Kick, 0.0, None);
        nova.cosmos = Some(ScriptCosmos {
            kind: CosmosKind::Supernova,
            force: 2.8,
        });
        let mut reignite = ev(12.0, "kaito", Action::PowerUp, 0.0, None);
        reignite.cosmos = Some(ScriptCosmos {
            kind: CosmosKind::ReigniteSun,
            force: 2.6,
        });
        let mut back = ev(20.0, "kaito", Action::Idle, 0.0, None);
        back.cosmos = Some(ScriptCosmos {
            kind: CosmosKind::ReturnToEarth,
            force: 3.2,
        });
        script.events = vec![launch, nova, reignite, back];
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        sim.seek(11.0);
        assert_eq!(sim.cosmos().sun_integrity, 0.0);
        assert!(
            sim.cosmos().light_factor() < 0.3,
            "sem Sol devia estar escuro"
        );
        // Reacendendo: integridade e luz sobem, supernova some.
        sim.seek(16.0);
        assert!(
            sim.cosmos().sun_integrity > 0.4,
            "Sol não reacendeu: {}",
            sim.cosmos().sun_integrity
        );
        assert!(sim.cosmos().supernova_age.is_none());
        assert!(sim.cosmos().light_factor() > 0.55);
        // Volta à Terra de dia: céu consertado.
        sim.seek(29.0);
        assert_eq!(sim.cosmos().sun_integrity, 1.0);
        assert!(sim.cosmos().altitude < 0.2);
        assert!(
            sim.cosmos().darkness() < 0.25,
            "amanhecer não chegou: {}",
            sim.cosmos().darkness()
        );
        // Seek para trás: Sol inteiro, sem resíduo da supernova.
        sim.seek(0.1);
        assert_eq!(sim.cosmos().sun_integrity, 1.0);
        assert_eq!(sim.cosmos().reignition_rate, 0.0);
    }

    #[test]
    fn test_evento_construction_constroi_entra_e_seek_reconstroi() {
        let mut script = EpisodeScript::demo();
        script.duration = 20.0;
        let mut build = ev(0.2, "kaito", Action::Build, 0.0, Some(CameraMode::Wide));
        build.construction = Some(ScriptConstruction {
            kind: ConstructionKind::BuildHouse,
            x: Some(640.0),
            seconds: 8.0,
            rows: 0,
        });
        let mut enter = ev(10.0, "ren", Action::Wave, 0.0, None);
        enter.construction = Some(ScriptConstruction {
            kind: ConstructionKind::EnterHouse,
            x: None,
            seconds: 14.0,
            rows: 0,
        });
        let mut boom = ev(14.0, "kaito", Action::Punch, 0.0, None);
        boom.destruction = Some(ScriptDestruction {
            kind: DestructionKind::Blast,
            x: Some(500.0),
            y: Some(470.0),
            radius: 240.0,
            force: 2.4,
        });
        script.events = vec![build, enter, boom];
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        sim.seek(4.0);
        assert!(sim.house().active);
        let placed = sim.house().bricks_placed();
        assert!(
            placed > 10 && placed < sim.house().bricks_total(),
            "parede parcial esperada: {placed}/{}",
            sim.house().bricks_total()
        );
        sim.seek(9.0);
        assert!(
            sim.house().is_done(),
            "casa não ficou pronta: {}",
            sim.house().progress
        );
        assert_eq!(sim.house().tiles_placed(), sim.house().tiles_total());
        sim.seek(12.5);
        assert!(
            sim.house().reveal > 0.85,
            "interior não abriu: {}",
            sim.house().reveal
        );
        assert!(sim.house().door_open > 0.9);
        // Explosão também quebra a casa construída.
        sim.seek(15.0);
        assert!(
            sim.house().integrity() < 0.95,
            "casa intacta após explosão: {}",
            sim.house().integrity()
        );
        assert!(!sim.house().pieces.is_empty());
        // Seek para trás: canteiro zerado, sem casa.
        sim.seek(0.1);
        assert!(!sim.house().active);
        assert_eq!(sim.house().progress, 0.0);
        // Duração inválida: erro nomeado.
        let mut bad = EpisodeScript::demo();
        let mut e = ev(0.5, "kaito", Action::Build, 0.0, None);
        e.construction = Some(ScriptConstruction {
            kind: ConstructionKind::BuildHouse,
            x: Some(640.0),
            seconds: -3.0,
            rows: 0,
        });
        bad.events = vec![e];
        let err = bad.validate().unwrap_err().to_string();
        assert!(err.contains("construção"), "erro sem nome: {err}");
    }

    #[test]
    fn test_pedreiro_manual_e_rio_no_roteiro_e_seek() {
        let mut script = EpisodeScript::demo();
        script.duration = 30.0;
        script.actors[0].x = 180.0;
        script.actors[1].x = 850.0;
        let mut build = ev(0.2, "kaito", Action::Build, 0.0, Some(CameraMode::Wide));
        build.construction = Some(ScriptConstruction {
            kind: ConstructionKind::BuildWallByHand,
            x: Some(760.0),
            seconds: 2.6,
            rows: 0,
        });
        let mut river = ev(0.2, "ren", Action::Idle, 0.0, None);
        river.environment = Some(ScriptEnvironment {
            kind: EnvironmentKind::River,
            x: Some(760.0),
            width: 620.0,
            depth: 92.0,
            flow: 180.0,
        });
        let mut ball = ev(0.4, "ren", Action::Wave, 0.0, None);
        ball.physics = Some(ScriptPhysics {
            kind: PhysicsKind::SpawnBall,
            x: Some(500.0),
            y: Some(520.0),
            vx: 0.0,
            vy: 0.0,
            count: 3,
            force: 2.2,
            radius: 320.0,
        });
        script.events = vec![build, river, ball];
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        sim.seek(1.2);
        assert!(
            sim.actors()[1].water_submersion > 0.5,
            "Ren no rio sem submersão: {}",
            sim.actors()[1].water_submersion
        );
        sim.seek(18.0);
        assert!(sim.house().manual_mason);
        assert!(
            sim.house().bricks_laid_by_hand >= 3,
            "pedreiro assentou poucos: {}",
            sim.house().bricks_laid_by_hand
        );
        assert_eq!(sim.house().bricks_placed(), sim.house().bricks_laid_by_hand);
        // Ren parado no rio foi empurrado pela correnteza.
        assert!(
            sim.actors()[1].pos.x > 900.0,
            "correnteza não empurrou o Ren: x {}",
            sim.actors()[1].pos.x
        );
        // Bola boiando foi levada rio abaixo.
        assert!(
            sim.physics().bodies[0].pos.x > 620.0,
            "bola não desceu o rio: x {}",
            sim.physics().bodies[0].pos.x
        );
        sim.seek(0.1);
        assert!(!sim.house().active && sim.environment().zones.is_empty());
    }

    #[test]
    fn test_cachoeira_e_orbita_no_roteiro() {
        let mut script = EpisodeScript::demo();
        script.duration = 12.0;
        let mut fall = ev(0.2, "kaito", Action::Wave, 0.0, Some(CameraMode::Wide));
        fall.environment = Some(ScriptEnvironment {
            kind: EnvironmentKind::Waterfall,
            x: Some(640.0),
            width: 560.0,
            depth: 88.0,
            flow: 220.0,
        });
        fall.camera_orbit = Some(1.0);
        script.events = vec![fall];
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        sim.seek(3.0);
        assert!(
            sim.environment().effect_at(640.0).fall_force > 900.0,
            "cachoeira do roteiro pesa"
        );
        assert!(
            sim.camera().orbit > 0.5,
            "órbita girou: {}",
            sim.camera().orbit
        );
        // Seek para trás reconstrói sem cachoeira nem órbita.
        sim.seek(0.1);
        assert_eq!(sim.environment().zones.len(), 0);
        assert!(
            sim.camera().orbit.abs() < 0.2,
            "órbita desfez: {}",
            sim.camera().orbit
        );
    }

    #[test]
    fn test_world_3d_no_roteiro_liga_cenario_3d() {
        // Rodada 29: decisão do Jhonatan — mundo 3D com
        // personagem anime 2D dentro, via campo do roteiro.
        let mut script = EpisodeScript::demo();
        assert!(!script.world_3d, "padrão histórico desligado");
        script.world_3d = true;
        let json = serde_json::to_string(&script).unwrap();
        assert!(json.contains("\"world_3d\":true"));
        let back: EpisodeScript = serde_json::from_str(&json).unwrap();
        assert!(back.world_3d);
        let sim = EpisodeSimulation::new(&back).unwrap();
        assert_eq!(sim.scene().world3d, 1.0, "cena 3D ligada na simulação");
        assert_eq!(sim.scene().rain_intensity, 0.0, "sem chuva 2D sobre o 3D");
    }

    #[test]
    fn test_evento_rocket_rua_espaco_lua_terra_e_seek_reconstroi() {
        let rk = |kind: RocketKind, x: Option<f32>, throttle: f32, tilt: f32, force: f32| {
            Some(ScriptRocket {
                kind,
                x,
                throttle,
                tilt,
                force,
            })
        };
        let mut script = EpisodeScript::demo();
        script.duration = 46.0;
        let mut spawn = ev(0.2, "kaito", Action::Wave, 0.0, Some(CameraMode::Wide));
        spawn.rocket = rk(RocketKind::SpawnRocket, Some(980.0), 1.0, 0.0, 2.2);
        let mut enter1 = ev(1.0, "kaito", Action::Drive, 0.0, None);
        enter1.rocket = rk(RocketKind::EnterRocket, None, 1.0, 0.0, 2.2);
        let mut enter2 = ev(1.6, "ren", Action::Sit, 0.0, None);
        enter2.rocket = rk(RocketKind::EnterRocket, None, 1.0, 0.0, 2.2);
        let mut ignite = ev(2.4, "kaito", Action::Drive, 0.0, None);
        ignite.rocket = rk(RocketKind::Ignite, None, 1.0, 0.0, 2.2);
        let mut cruise = ev(9.0, "kaito", Action::Drive, 0.0, None);
        cruise.rocket = rk(RocketKind::Thrust, None, 0.22, -0.35, 2.2);
        let mut maneuver = ev(11.0, "ren", Action::Sit, 0.0, None);
        maneuver.rocket = rk(RocketKind::Maneuver, None, 0.22, -0.7, 1.6);
        let mut land_moon = ev(14.0, "kaito", Action::Drive, 0.0, None);
        land_moon.rocket = rk(RocketKind::LandMoon, None, 0.0, 0.0, 2.2);
        let mut exit1 = ev(23.0, "kaito", Action::Wave, 0.0, None);
        exit1.rocket = rk(RocketKind::ExitRocket, None, 0.0, 0.0, 2.2);
        let mut exit2 = ev(23.8, "ren", Action::Wave, 0.0, None);
        exit2.rocket = rk(RocketKind::ExitRocket, None, 0.0, 0.0, 2.2);
        let mut back1 = ev(27.0, "kaito", Action::Drive, 0.0, None);
        back1.rocket = rk(RocketKind::EnterRocket, None, 1.0, 0.0, 2.2);
        let mut back2 = ev(27.6, "ren", Action::Sit, 0.0, None);
        back2.rocket = rk(RocketKind::EnterRocket, None, 1.0, 0.0, 2.2);
        let mut takeoff = ev(28.4, "kaito", Action::Drive, 0.0, None);
        takeoff.rocket = rk(RocketKind::Ignite, None, 0.85, 0.0, 2.2);
        let mut land_earth = ev(32.0, "kaito", Action::Drive, 0.0, None);
        land_earth.rocket = rk(RocketKind::LandEarth, None, 0.0, 0.0, 2.2);
        script.events = vec![
            spawn, enter1, enter2, ignite, cruise, maneuver, land_moon, exit1, exit2, back1, back2,
            takeoff, land_earth,
        ];
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        // Subida sincronizada: altitude do cosmos acompanha o foguete.
        sim.seek(8.0);
        assert!(
            sim.cosmos().altitude > 0.55,
            "altitude não acompanhou: {}",
            sim.cosmos().altitude
        );
        assert!(sim.rocket().airborne());
        assert_eq!(sim.rocket().pilot.as_deref(), Some("kaito"));
        assert_eq!(sim.rocket().passenger.as_deref(), Some("ren"));
        // Ocupantes sentados na cápsula (perto do foguete).
        for a in sim.actors() {
            assert!(
                a.pos.distance(sim.rocket().center()) < 220.0,
                "ocupante fora da cápsula: {:?} x {:?}",
                a.pos,
                sim.rocket().pos
            );
        }
        sim.seek(13.5);
        assert!(
            sim.cosmos().altitude > 0.9,
            "não chegou ao espaço: {}",
            sim.cosmos().altitude
        );
        assert!(sim.cosmos().gravity_factor() < 0.1);
        assert!(sim.cosmos().air_density() < 0.05);
        // Pouso na Lua: superfície aproximada, foguete estacionado nela.
        sim.seek(22.5);
        assert_eq!(sim.cosmos().moon_approach, 1.0, "Lua não aproximou");
        assert_eq!(
            sim.rocket().mode,
            RocketMode::Parked,
            "não pousou na Lua: pos={:?} vel={:?}",
            sim.rocket().pos,
            sim.rocket().vel
        );
        assert_eq!(sim.rocket().landed_on, LandedOn::Moon);
        assert!(
            sim.rocket().integrity > 0.9,
            "pouso lunar feriu: {}",
            sim.rocket().integrity
        );
        // Pisando na Lua: chão lunar e gravidade dela.
        sim.seek(26.0);
        for a in sim.actors() {
            assert!(a.grounded, "ator flutuando na Lua: {:?}", a.pos);
            assert!(
                (a.gravity_scale - 0.16).abs() < 0.01,
                "gravidade lunar: {}",
                a.gravity_scale
            );
            assert!(
                (a.pos.y - sim.cosmos().moon_surface_y(a.pos.x)).abs() < 3.0,
                "ator fora da superfície: {:?} chão {}",
                a.pos,
                sim.cosmos().moon_surface_y(a.pos.x)
            );
        }
        // Retorno: pousa de volta na plataforma da rua, inteiro.
        sim.seek(45.0);
        assert!(
            sim.cosmos().altitude < 0.05,
            "não voltou: {}",
            sim.cosmos().altitude
        );
        assert_eq!(
            sim.rocket().mode,
            RocketMode::Parked,
            "não pousou na Terra: pos={:?} vel={:?}",
            sim.rocket().pos,
            sim.rocket().vel
        );
        assert_eq!(sim.rocket().landed_on, LandedOn::Earth);
        assert!(
            (sim.rocket().pos.x - 980.0).abs() < 40.0,
            "fora da plataforma: {}",
            sim.rocket().pos.x
        );
        assert!(sim.rocket().integrity > 0.9);
        // Seek para trás reconstrói tudo (foguete inteiro na rua).
        sim.seek(0.1);
        assert!(!sim.rocket().active);
        assert_eq!(sim.cosmos().altitude, 0.0);
        assert_eq!(sim.cosmos().moon_approach, 0.0);
        // Validação nomeada: acelerador/inclinação/força fora do válido.
        for bad_rk in [
            ScriptRocket {
                kind: RocketKind::Ignite,
                x: None,
                throttle: 1.5,
                tilt: 0.0,
                force: 2.2,
            },
            ScriptRocket {
                kind: RocketKind::Thrust,
                x: None,
                throttle: 0.5,
                tilt: 2.0,
                force: 2.2,
            },
            ScriptRocket {
                kind: RocketKind::Maneuver,
                x: None,
                throttle: 0.5,
                tilt: 0.0,
                force: -1.0,
            },
        ] {
            let mut bad = EpisodeScript::demo();
            let mut e = ev(0.5, "kaito", Action::Idle, 0.0, None);
            e.rocket = Some(bad_rk);
            bad.events = vec![e];
            let err = bad.validate().unwrap_err().to_string();
            assert!(err.contains("foguete"), "erro sem nome: {err}");
        }
    }

    #[test]
    fn test_evento_vehicle_dirige_freia_e_seek_reconstroi() {
        let mut script = EpisodeScript::demo();
        script.duration = 14.0;
        let mut spawn = ev(0.2, "kaito", Action::Wave, 0.0, None);
        spawn.vehicle = Some(ScriptVehicle {
            kind: VehicleKind::SpawnCar,
            x: Some(360.0),
            throttle: 0.0,
        });
        let mut enter = ev(0.4, "kaito", Action::Drive, 0.0, None);
        enter.vehicle = Some(ScriptVehicle {
            kind: VehicleKind::EnterCar,
            x: None,
            throttle: 0.0,
        });
        let mut passenger = ev(0.5, "ren", Action::Sit, 0.0, None);
        passenger.vehicle = Some(ScriptVehicle {
            kind: VehicleKind::EnterCar,
            x: None,
            throttle: 0.0,
        });
        let mut drive = ev(1.0, "kaito", Action::Drive, 0.0, None);
        drive.vehicle = Some(ScriptVehicle {
            kind: VehicleKind::Drive,
            x: None,
            throttle: 1.0,
        });
        let mut brake = ev(3.2, "kaito", Action::Drive, 0.0, None);
        brake.vehicle = Some(ScriptVehicle {
            kind: VehicleKind::Brake,
            x: None,
            throttle: 0.0,
        });
        let mut exit = ev(6.0, "kaito", Action::Wave, 0.0, None);
        exit.vehicle = Some(ScriptVehicle {
            kind: VehicleKind::ExitCar,
            x: None,
            throttle: 0.0,
        });
        script.events = vec![spawn, enter, passenger, drive, brake, exit];
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        sim.seek(2.6);
        assert!(
            sim.vehicle().active && sim.vehicle().x > 560.0,
            "carro não andou: {}",
            sim.vehicle().x
        );
        assert_eq!(sim.vehicle().driver.as_deref(), Some("kaito"));
        assert_eq!(sim.vehicle().passenger.as_deref(), Some("ren"));
        // Ocupantes vão sentados dentro do carro.
        let kaito = &sim.actors()[0];
        assert!((kaito.pos.x - sim.vehicle().seat_pos(true).x).abs() < 2.0);
        sim.seek(5.5);
        assert_eq!(sim.vehicle().vx, 0.0, "freio parou o carro");
        assert!(
            !sim.vehicle().skid_marks.is_empty(),
            "derrapagem deixou marcas"
        );
        sim.seek(6.5);
        assert!(sim.vehicle().driver.is_none(), "motorista saiu");
        // Seek para trás: sem carro.
        sim.seek(0.1);
        assert!(!sim.vehicle().active);
        // Acelerador inválido: erro nomeado.
        let mut bad = EpisodeScript::demo();
        let mut e = ev(0.5, "kaito", Action::Drive, 0.0, None);
        e.vehicle = Some(ScriptVehicle {
            kind: VehicleKind::Drive,
            x: None,
            throttle: 3.0,
        });
        bad.events = vec![e];
        let err = bad.validate().unwrap_err().to_string();
        assert!(err.contains("veículo"), "erro sem nome: {err}");
    }

    #[test]
    fn test_soco_chute_esquiva_ko_e_revive_no_roteiro() {
        // Kaito soca Ren de perto: HP cai 12; Ren esquiva do
        // próximo; chutes derrubam em KO; Revive levanta.
        let mut script = EpisodeScript::demo();
        script.duration = 14.0;
        script.actors[0].x = 500.0;
        script.actors[1].x = 640.0;
        let mut ko = ev(6.0, "ren", Action::Idle, 0.0, None);
        ko.health = Some(ScriptHealth {
            kind: HealthKind::Damage,
            amount: 99.0,
        });
        let mut revive = ev(9.0, "ren", Action::Wave, 0.0, None);
        revive.health = Some(ScriptHealth {
            kind: HealthKind::Revive,
            amount: 55.0,
        });
        script.events = vec![
            ev(0.5, "kaito", Action::Punch, 0.0, None),
            ev(2.0, "ren", Action::Dodge, 0.0, None),
            ev(2.05, "kaito", Action::Punch, 0.0, None),
            ko,
            revive,
        ];
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        sim.seek(1.5);
        let ren = &sim.actors()[1];
        assert!(
            ren.hp < 92.0 && ren.hp > 80.0,
            "soco devia tirar ~12 HP: {}",
            ren.hp
        );
        assert!(ren.bruises >= 1);
        sim.seek(3.0);
        let ren = &sim.actors()[1];
        assert!(ren.hp > 80.0, "esquiva devia evitar o 2º soco: {}", ren.hp);
        sim.seek(7.0);
        let ren = &sim.actors()[1];
        assert!(
            ren.is_ko() && ren.action == Action::KnockedOut,
            "dano de 99 devia derrubar: hp={}",
            ren.hp
        );
        sim.seek(10.0);
        let ren = &sim.actors()[1];
        assert!(
            !ren.is_ko() && ren.hp >= 55.0,
            "revive falhou: hp={}",
            ren.hp
        );
        // Seek para trás desfaz dano/KO (determinístico).
        sim.seek(0.2);
        assert_eq!(sim.actors()[1].hp, 100.0);
        // Health inválido: erro nomeado.
        let mut bad = EpisodeScript::demo();
        let mut e = ev(0.5, "kaito", Action::Idle, 0.0, None);
        e.health = Some(ScriptHealth {
            kind: HealthKind::Heal,
            amount: -3.0,
        });
        bad.events = vec![e];
        let err = bad.validate().unwrap_err().to_string();
        assert!(err.contains("saúde"), "erro sem nome: {err}");
    }

    #[test]
    fn test_explosao_fere_quem_esta_perto_e_pupa_quem_esta_longe() {
        let mut script = EpisodeScript::demo();
        script.duration = 4.0;
        script.actors[0].x = 400.0;
        script.actors[1].x = 1150.0;
        let mut boom = ev(0.5, "kaito", Action::PowerUp, 0.0, None);
        boom.destruction = Some(ScriptDestruction {
            kind: DestructionKind::Explosion,
            x: Some(430.0),
            y: Some(500.0),
            radius: 260.0,
            force: 2.0,
        });
        script.events = vec![boom];
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        sim.seek(1.2);
        assert!(
            sim.actors()[0].hp < 85.0,
            "explosão perto não feriu: {}",
            sim.actors()[0].hp
        );
        assert_eq!(
            sim.actors()[1].hp,
            100.0,
            "explosão longe feriu quem não devia"
        );
    }

    #[test]
    fn test_objetos_fisicos_pilha_soco_explosao_e_seek() {
        // Pilha de caixas + bola + barril pelo roteiro; soco lança a
        // caixa da frente; explosão derruba a pilha; seek desfaz.
        let mut script = EpisodeScript::demo();
        script.duration = 10.0;
        script.actors[0].x = 420.0;
        script.actors[1].x = 1080.0;
        let phys = |kind: PhysicsKind, x: f32| ScriptPhysics {
            kind,
            x: Some(x),
            y: None,
            vx: 0.0,
            vy: 0.0,
            count: 3,
            force: 2.2,
            radius: 320.0,
        };
        let mut stack = ev(0.2, "kaito", Action::Wave, 0.0, None);
        stack.physics = Some(phys(PhysicsKind::SpawnStack, 820.0));
        let mut crate_ev = ev(0.2, "kaito", Action::Idle, 0.0, None);
        crate_ev.physics = Some(phys(PhysicsKind::SpawnCrate, 560.0));
        let mut ball = ev(0.2, "ren", Action::Idle, 0.0, None);
        let mut ball_phys = phys(PhysicsKind::SpawnBall, 980.0);
        ball_phys.y = Some(300.0);
        ball.physics = Some(ball_phys);
        let mut boom = ev(5.0, "kaito", Action::PowerUp, 0.0, None);
        boom.destruction = Some(ScriptDestruction {
            kind: DestructionKind::Explosion,
            x: Some(820.0),
            y: Some(520.0),
            radius: 380.0,
            force: 3.0,
        });
        script.events = vec![
            stack,
            crate_ev,
            ball,
            ev(2.0, "kaito", Action::Punch, 0.0, None),
            boom,
        ];
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        sim.seek(1.8);
        assert_eq!(sim.physics().bodies.len(), 8, "pilha 6 + caixa + bola");
        let top_before = sim
            .physics()
            .bodies
            .iter()
            .map(|b| b.pos.y)
            .fold(f32::MAX, f32::min);
        assert!(
            top_before < sim.ground_y() - 150.0,
            "pilha de pé: topo {top_before}"
        );
        sim.seek(3.2);
        let loose = sim
            .physics()
            .bodies
            .iter()
            .filter(|b| b.kind == BodyKind::Crate)
            .map(|b| b.pos.x)
            .fold(f32::MIN, f32::max);
        assert!(loose > 600.0, "soco lançou a caixa solta: x máx {loose}");
        sim.seek(8.0);
        let top_after = sim
            .physics()
            .bodies
            .iter()
            .filter(|b| b.kind == BodyKind::Crate)
            .map(|b| b.pos.y)
            .fold(f32::MAX, f32::min);
        assert!(
            top_after > top_before + 40.0
                || sim
                    .physics()
                    .bodies
                    .iter()
                    .any(|b| b.kind == BodyKind::Plank),
            "explosão derrubou/quebrou a pilha: topo {top_before} -> {top_after}"
        );
        // Seek para trás: mundo físico vazio de novo.
        sim.seek(0.1);
        assert!(sim.physics().bodies.is_empty());
        // Física inválida: erro nomeado.
        let mut bad = EpisodeScript::demo();
        let mut e = ev(0.5, "kaito", Action::Idle, 0.0, None);
        let mut ph = phys(PhysicsKind::SpawnStack, 600.0);
        ph.count = 9;
        e.physics = Some(ph);
        bad.events = vec![e];
        let err = bad.validate().unwrap_err().to_string();
        assert!(err.contains("física"), "erro sem nome: {err}");
    }

    #[test]
    fn test_agarrar_carregar_arremessar_e_seek_desfaz() {
        // Kaito agarra a caixa, anda freado pelo peso e arremessa;
        // seek para trás desfaz o agarrão.
        let mut script = EpisodeScript::demo();
        script.duration = 8.0;
        script.actors[0].x = 300.0;
        script.actors[1].x = 1120.0;
        let phys = |kind: PhysicsKind, x: Option<f32>, force: f32| ScriptPhysics {
            kind,
            x,
            y: None,
            vx: 0.0,
            vy: 0.0,
            count: 3,
            force,
            radius: 320.0,
        };
        let mut spawn = ev(0.2, "kaito", Action::Idle, 0.0, None);
        spawn.physics = Some(phys(PhysicsKind::SpawnCrate, Some(385.0), 2.2));
        let mut grab = ev(0.8, "kaito", Action::Grab, 0.0, None);
        grab.physics = Some(phys(PhysicsKind::Grab, None, 2.2));
        let mut throw = ev(3.4, "kaito", Action::Throw, 0.0, None);
        throw.physics = Some(phys(PhysicsKind::Throw, None, 1.5));
        script.events = vec![
            spawn,
            grab,
            ev(1.6, "kaito", Action::Walk, 320.0, None),
            throw,
        ];
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        sim.seek(1.5);
        assert_eq!(sim.physics().bodies[0].held_by, Some(0), "caixa na mão");
        assert_eq!(sim.actors()[0].carry_mass, 14.0);
        let crate_y = sim.physics().bodies[0].pos.y;
        assert!(
            crate_y < sim.ground_y() - 80.0,
            "levantou a caixa: y {crate_y}"
        );
        // Andando com 320 pedidos, o peso freia p/ ~117 (175 x 0,67).
        sim.seek(2.8);
        let vx = sim.actors()[0].vel.x;
        assert!(vx > 80.0 && vx < 140.0, "peso freou a caminhada: vx {vx}");
        let held_x = sim.physics().bodies[0].pos.x;
        assert!(
            (held_x - sim.actors()[0].pos.x - 49.0).abs() < 30.0,
            "caixa acompanha as mãos: caixa {held_x} ator {}",
            sim.actors()[0].pos.x
        );
        // Arremesso: sai da mão voando p/ frente e p/ cima, girando.
        sim.seek(3.47);
        let body = &sim.physics().bodies[0];
        assert!(body.held_by.is_none() && sim.actors()[0].carry_mass == 0.0);
        assert!(
            body.vel.x > 140.0 && body.pos.y < sim.ground_y() - 100.0,
            "voou no arremesso: vel {:?} pos {:?}",
            body.vel,
            body.pos
        );
        assert!(body.ang_vel.abs() > 0.5, "girando: {}", body.ang_vel);
        // Seek para trás: caixa no chão, mãos livres.
        sim.seek(0.5);
        assert!(sim.physics().bodies[0].held_by.is_none());
        assert_eq!(sim.actors()[0].carry_mass, 0.0);
        // Força de arremesso inválida: erro nomeado.
        let mut bad = EpisodeScript::demo();
        let mut e = ev(0.5, "kaito", Action::Throw, 0.0, None);
        e.physics = Some(phys(PhysicsKind::Throw, None, 99.0));
        bad.events = vec![e];
        let err = bad.validate().unwrap_err().to_string();
        assert!(err.contains("física"), "erro sem nome: {err}");
    }

    #[test]
    fn test_soltar_cai_e_ko_larga_o_objeto() {
        // Ren agarra a bola, solta (cai e assenta), agarra de novo
        // e o KO faz a mão abrir.
        let mut script = EpisodeScript::demo();
        script.duration = 9.0;
        script.actors[0].x = 200.0;
        script.actors[1].x = 900.0;
        let phys = |kind: PhysicsKind, x: Option<f32>| ScriptPhysics {
            kind,
            x,
            y: None,
            vx: 0.0,
            vy: 0.0,
            count: 3,
            force: 2.2,
            radius: 320.0,
        };
        let mut spawn = ev(0.2, "ren", Action::Idle, 0.0, None);
        spawn.physics = Some(phys(PhysicsKind::SpawnBall, Some(820.0)));
        let mut grab = ev(0.8, "ren", Action::Grab, 0.0, None);
        grab.physics = Some(phys(PhysicsKind::Grab, None));
        let mut drop = ev(2.0, "ren", Action::Idle, 0.0, None);
        drop.physics = Some(phys(PhysicsKind::Drop, None));
        let mut grab2 = ev(4.2, "ren", Action::Grab, 0.0, None);
        grab2.physics = Some(phys(PhysicsKind::Grab, None));
        let mut ko = ev(5.6, "ren", Action::Idle, 0.0, None);
        ko.health = Some(ScriptHealth {
            kind: HealthKind::Damage,
            amount: 200.0,
        });
        script.events = vec![spawn, grab, drop, grab2, ko];
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        sim.seek(1.6);
        assert_eq!(
            sim.physics().bodies[0].held_by,
            Some(1),
            "bola na mão do Ren"
        );
        sim.seek(3.6);
        let ball = &sim.physics().bodies[0];
        assert!(ball.held_by.is_none(), "soltou");
        assert!(
            ball.pos.y > sim.ground_y() - 45.0,
            "caiu e assentou no chão: y {}",
            ball.pos.y
        );
        sim.seek(5.2);
        assert_eq!(sim.physics().bodies[0].held_by, Some(1), "agarrou de novo");
        sim.seek(6.2);
        assert!(sim.actors()[1].is_ko());
        assert!(
            sim.physics().bodies[0].held_by.is_none(),
            "KO largou a bola"
        );
        assert_eq!(sim.actors()[1].carry_mass, 0.0);
    }

    #[test]
    fn test_escalar_parede_pelo_roteiro_move_vy() {
        let mut script = EpisodeScript::demo();
        script.duration = 9.0;
        script.actors[0].x = 500.0;
        script.actors[1].x = 1100.0;
        let mut up = ev(0.2, "kaito", Action::Climb, 0.0, None);
        up.move_vy = Some(-130.0);
        let mut down = ev(3.2, "kaito", Action::Climb, 0.0, None);
        down.move_vy = Some(170.0);
        script.events = vec![up, down];
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        let ground = sim.ground_y();
        sim.seek(3.0);
        assert!(
            sim.actors()[0].pos.y < ground - 280.0,
            "escalou pelo roteiro: y {} chão {ground}",
            sim.actors()[0].pos.y
        );
        assert_eq!(sim.actors()[0].action, Action::Climb);
        sim.seek(6.0);
        assert!(
            sim.actors()[0].grounded && sim.actors()[0].action == Action::Idle,
            "desceu e pousou de pé"
        );
        // Seek para trás desfaz a escalada.
        sim.seek(0.1);
        assert!((sim.actors()[0].pos.y - ground).abs() < 1.0);
        // move_vy absurdo: erro nomeado na validação.
        let mut bad = EpisodeScript::demo();
        let mut e = ev(0.5, "kaito", Action::Climb, 0.0, None);
        e.move_vy = Some(-900.0);
        bad.events = vec![e];
        assert!(bad.validate().unwrap_err().to_string().contains("move_vy"));
    }

    #[test]
    fn test_projetil_escudo_reflete_e_rajada_no_roteiro() {
        // Kaito dispara, Ren reflete com escudo e a esfera volta
        // acertando o Kaito; depois rajada em leque; seek desfaz.
        let mut script = EpisodeScript::demo();
        script.duration = 10.0;
        script.actors[0].x = 320.0;
        script.actors[1].x = 940.0;
        let pj = |kind: ProjectileKind, force: f32, count: usize| ScriptProjectile {
            kind,
            vx: 0.0,
            vy: 0.0,
            force,
            count,
        };
        let mut shield = ev(0.2, "ren", Action::Shield, 0.0, None);
        shield.projectile = Some(pj(ProjectileKind::Shield, 2.2, 5));
        let mut fire = ev(1.0, "kaito", Action::Blast, 0.0, None);
        fire.projectile = Some(pj(ProjectileKind::Fire, 2.4, 5));
        let mut volley = ev(5.0, "ren", Action::Blast, 0.0, None);
        volley.projectile = Some(pj(ProjectileKind::Volley, 3.0, 5));
        script.events = vec![shield, fire, volley];
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        sim.seek(1.45);
        assert_eq!(sim.projectiles().projectiles.len(), 1, "esfera voando");
        assert!(
            sim.projectiles().projectiles[0].vel.x > 400.0,
            "indo p/ o Ren"
        );
        sim.seek(2.2);
        let sh = sim.projectiles().shield_of(1).expect("escudo do Ren");
        assert!(
            sh.active && sh.integrity < 1.0,
            "escudo refletiu e gastou: {}",
            sh.integrity
        );
        assert_eq!(sim.actors()[1].hp, 100.0, "Ren não apanhou atrás do escudo");
        sim.seek(4.2);
        assert!(
            sim.actors()[0].hp < 92.0,
            "esfera refletida acertou quem atirou: hp {}",
            sim.actors()[0].hp
        );
        sim.seek(5.35);
        assert!(
            sim.projectiles().projectiles.len() >= 4,
            "rajada em leque voando: {}",
            sim.projectiles().projectiles.len()
        );
        // Seek para trás: sem projétil, sem escudo, HP inteiro.
        sim.seek(0.1);
        assert!(sim.projectiles().projectiles.is_empty());
        assert!(sim.projectiles().shields.is_empty());
        assert_eq!(sim.actors()[0].hp, 100.0);
        // Projétil inválido: erro nomeado.
        let mut bad = EpisodeScript::demo();
        let mut e = ev(0.5, "kaito", Action::Blast, 0.0, None);
        e.projectile = Some(pj(ProjectileKind::Volley, 2.2, 99));
        bad.events = vec![e];
        let err = bad.validate().unwrap_err().to_string();
        assert!(err.contains("projétil"), "erro sem nome: {err}");
    }

    #[test]
    fn test_terreno_agua_gelo_lama_no_roteiro_e_seek() {
        let mut script = EpisodeScript::demo();
        script.duration = 12.0;
        script.actors[0].x = 260.0;
        script.actors[1].x = 1080.0;
        let zone = |kind: EnvironmentKind, x: f32, width: f32, depth: f32| ScriptEnvironment {
            kind,
            x: Some(x),
            width,
            depth,
            flow: 165.0,
        };
        let mut ice = ev(0.2, "kaito", Action::Wave, 0.0, None);
        ice.environment = Some(zone(EnvironmentKind::Ice, 520.0, 520.0, 30.0));
        let mut mud = ev(0.2, "ren", Action::Wave, 0.0, None);
        mud.environment = Some(zone(EnvironmentKind::Mud, 1020.0, 380.0, 65.0));
        let run = ev(1.2, "kaito", Action::Run, 340.0, None);
        let mut crate_ev = ev(1.2, "ren", Action::Wave, 0.0, None);
        crate_ev.physics = Some(ScriptPhysics {
            kind: PhysicsKind::SpawnCrate,
            x: Some(520.0),
            y: None,
            vx: 430.0,
            vy: 0.0,
            count: 3,
            force: 2.2,
            radius: 320.0,
        });
        script.events = vec![ice, mud, run, crate_ev];
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        sim.seek(2.2);
        assert_eq!(sim.environment().zones.len(), 2, "gelo e lama na cena");
        let a = &sim.actors()[0];
        assert!(
            a.terrain_traction < 0.35,
            "Kaito no gelo: tração {}",
            a.terrain_traction
        );
        assert!(
            sim.physics().bodies[0].pos.x > 700.0,
            "caixa deslizou no gelo: x {}",
            sim.physics().bodies[0].pos.x
        );
        // Ren parado na lama: afunda e velocidade cortada.
        let ren = &sim.actors()[1];
        assert!(
            ren.terrain_sink > 8.0,
            "Ren afundando na lama: {}",
            ren.terrain_sink
        );
        assert!(ren.terrain_speed_factor < 0.6);
        // Seek para trás desfaz o terreno.
        sim.seek(0.1);
        assert!(sim.environment().zones.is_empty());
        // Terreno inválido: erro nomeado.
        let mut bad = EpisodeScript::demo();
        let mut e = ev(0.5, "kaito", Action::Wave, 0.0, None);
        e.environment = Some(zone(EnvironmentKind::Water, 640.0, 40.0, 70.0));
        bad.events = vec![e];
        let err = bad.validate().unwrap_err().to_string();
        assert!(err.contains("terreno"), "erro sem nome: {err}");
    }
    #[test]
    fn test_corda_plataforma_no_roteiro_e_seek() {
        let mut script = EpisodeScript::demo();
        script.duration = 14.0;
        script.actors[0].x = 300.0;
        script.actors[1].x = 980.0;
        let rp = |kind: RopeEventKind,
                  x: f32,
                  y: f32,
                  length: f32,
                  force: f32,
                  range: f32,
                  speed: f32| ScriptRope {
            kind,
            x: Some(x),
            y: Some(y),
            length,
            force,
            range,
            speed,
            vertical: false,
        };
        let mut spawn = ev(0.2, "kaito", Action::Wave, 0.0, None);
        spawn.rope = Some(rp(
            RopeEventKind::SpawnRope,
            520.0,
            110.0,
            330.0,
            2.0,
            0.0,
            140.0,
        ));
        let mut plat = ev(0.2, "ren", Action::Wave, 0.0, None);
        // Plataforma sob o Ren? Não: nasce à esquerda dele e o
        // teste de carregar usa o Kaito pulando nela via suporte
        // direto abaixo; aqui ela só precisa andar.
        plat.rope = Some(rp(
            RopeEventKind::SpawnPlatform,
            860.0,
            420.0,
            300.0,
            2.2,
            150.0,
            150.0,
        ));
        let mut swing = ev(1.0, "kaito", Action::Wave, 0.0, None);
        swing.rope = Some(rp(
            RopeEventKind::Swing,
            520.0,
            440.0,
            320.0,
            3.2,
            0.0,
            140.0,
        ));
        script.events = vec![spawn, plat, swing];
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        sim.seek(2.6);
        assert_eq!(sim.ropes().ropes.len(), 1);
        assert_eq!(sim.ropes().platforms.len(), 1);
        assert!(
            (sim.ropes().ropes[0].end().x - 520.0).abs() > 45.0,
            "peso balançando: x {}",
            sim.ropes().ropes[0].end().x
        );
        assert!(
            (sim.ropes().platforms[0].pos.x - 860.0).abs() > 40.0,
            "plataforma andando: x {}",
            sim.ropes().platforms[0].pos.x
        );
        // Corte pelo roteiro derruba o peso.
        let mut script2 = script.clone();
        let mut cut = ev(3.2, "kaito", Action::Kick, 0.0, None);
        cut.rope = Some(rp(RopeEventKind::Cut, 520.0, 440.0, 320.0, 2.2, 0.0, 140.0));
        script2.events.push(cut);
        let mut sim2 = EpisodeSimulation::new(&script2).unwrap();
        sim2.seek(5.4);
        assert!(sim2.ropes().ropes[0].broken);
        assert!(
            sim2.ropes().ropes[0].end().y > sim2.ground_y() - 70.0,
            "peso caiu no chão: {}",
            sim2.ropes().ropes[0].end().y
        );
        // Seek para trás desfaz corda e plataforma.
        sim.seek(0.1);
        assert!(sim.ropes().ropes.is_empty() && sim.ropes().platforms.is_empty());
        // Corda inválida: erro nomeado.
        let mut bad = EpisodeScript::demo();
        let mut e = ev(0.5, "kaito", Action::Wave, 0.0, None);
        e.rope = Some(rp(
            RopeEventKind::SpawnRope,
            520.0,
            110.0,
            900.0,
            2.0,
            0.0,
            140.0,
        ));
        bad.events = vec![e];
        let err = bad.validate().unwrap_err().to_string();
        assert!(err.contains("corda"), "erro sem nome: {err}");
    }

    #[test]
    fn test_objetos_de_rua_no_roteiro_com_seek_e_validacao() {
        let mut script = EpisodeScript::demo();
        script.duration = 10.0;
        script.actors[0].x = 300.0;
        script.actors[1].x = 980.0;
        let pr = |kind: PropEventKind, x: f32, dir: f32| ScriptProp {
            kind,
            x: Some(x),
            dir,
        };
        let mut hyd = ev(0.2, "kaito", Action::Wave, 0.0, None);
        hyd.prop = Some(pr(PropEventKind::SpawnHydrant, 420.0, 1.0));
        let mut tree = ev(0.2, "ren", Action::Wave, 0.0, None);
        tree.prop = Some(pr(PropEventKind::SpawnTree, 900.0, -1.0));
        let mut lamp = ev(0.3, "kaito", Action::Wave, 0.0, None);
        lamp.prop = Some(pr(PropEventKind::SpawnStreetLamp, 640.0, 1.0));
        let mut open = ev(1.0, "kaito", Action::Wave, 0.0, None);
        open.prop = Some(pr(PropEventKind::Toggle, 420.0, 1.0));
        script.events = vec![hyd, tree, lamp, open];
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        sim.seek(2.0);
        assert_eq!(sim.props().props.len(), 3);
        assert!(sim.props().props[0].jetting(), "jato aberto pelo roteiro");
        assert!(sim.props().droplet_count() > 20, "gotas no ar");
        assert!(sim.props().props[2].lamp_lit(sim.time()), "poste aceso");
        // Seek para trás desfaz tudo.
        sim.seek(0.1);
        assert!(sim.props().props.is_empty());
        // Dir inválida: erro nomeado.
        let mut bad = EpisodeScript::demo();
        let mut e = ev(0.5, "kaito", Action::Wave, 0.0, None);
        e.prop = Some(pr(PropEventKind::SpawnTree, 500.0, 2.0));
        bad.events = vec![e];
        let err = bad.validate().unwrap_err().to_string();
        assert!(err.contains("objeto de rua"), "erro sem nome: {err}");
    }

    #[test]
    fn test_valores_extremos_rejeitados_com_erro_nomeado() {
        // Item 19: extremo vira erro nomeado, nunca panic/OOM.
        type CasoExtremo = (&'static str, Box<dyn Fn(&mut EpisodeScript)>);
        let casos: Vec<CasoExtremo> = vec![
            ("fps", Box::new(|s| s.fps = 100_000)),
            ("largura", Box::new(|s| s.width = 100_000)),
            ("altura", Box::new(|s| s.height = 100_000)),
            ("duração", Box::new(|s| s.duration = 1e9)),
            ("duração", Box::new(|s| s.duration = f32::NAN)),
            ("atores", Box::new(|s| s.actors.clear())),
            ("bgm_volume", Box::new(|s| s.bgm_volume = f32::INFINITY)),
            ("posição", Box::new(|s| s.actors[0].x = f32::NAN)),
            ("posição", Box::new(|s| s.actors[0].facing = 0.0)),
            (
                "DSP",
                Box::new(|s| s.actors[0].dsp.as_mut().unwrap().pitch_ratio = 100.0),
            ),
            ("move_vx", Box::new(|s| s.events[0].move_vx = Some(1e9))),
            (
                "move_vx",
                Box::new(|s| s.events[0].speed_lines = Some(f32::NAN)),
            ),
        ];
        for (trecho, muta) in casos {
            let mut script = EpisodeScript::demo();
            muta(&mut script);
            let err = script.validate().unwrap_err().to_string();
            assert!(err.contains(trecho), "esperava '{trecho}' em: {err}");
        }
        // Bordas válidas continuam válidas: fps alto razoável, ator
        // nascendo fora da tela, evento no último instante.
        let mut script = EpisodeScript::demo();
        script.fps = 120;
        script.actors[0].x = -400.0;
        script.events[0].time = script.duration - 0.001;
        assert!(script.validate().is_ok());
        // Seek com NaN/infinito não envenena o relógio.
        let mut sim = EpisodeSimulation::new(&EpisodeScript::demo()).unwrap();
        sim.seek(1.0);
        sim.seek(f32::NAN);
        sim.seek(f32::INFINITY);
        assert!(sim.time().is_finite() && (sim.time() - 1.0).abs() < 0.01);
        sim.seek(999.0);
        assert!((sim.time() - sim.duration()).abs() < 0.01);
    }

    fn hash_frame(sim: &EpisodeSimulation) -> u64 {
        let mut pixmap = Pixmap::new(sim.width() as u32, sim.height() as u32).unwrap();
        sim.render_to(&mut pixmap);
        pixmap.data().iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
            (h ^ *b as u64).wrapping_mul(0x100_0000_01b3)
        })
    }

    #[test]
    fn test_fuzz_roteiros_deterministicos_sem_panic() {
        // Item 13: fuzz com seed fixa — mesmos roteiros a cada run.
        // 24 episódios sintéticos misturando ações e sistemas
        // (destruição, física, projétil, terreno, rua) precisam
        // simular até o fim com estado finito e seek determinístico:
        // ir ao fim, voltar e ir de novo = mesmo frame, bit a bit.
        use anime_core::Rng;
        let acoes = [
            "Idle", "Walk", "Run", "Jump", "Punch", "Kick", "Dodge", "HitReact", "PowerUp", "Sit",
            "Wave", "Crouch", "Build", "Grab", "Carry", "Throw", "Blast", "Shield", "Climb",
        ];
        let mut rng = Rng::new(0xA17E_2026);
        for caso in 0..24 {
            let mut script = EpisodeScript::demo();
            script.width = 640;
            script.height = 360;
            script.duration = 4.0;
            script.actors[0].x = 140.0;
            script.actors[1].x = 500.0;
            let mut events = Vec::new();
            for i in 0..14 {
                let t = 0.1 + i as f32 * 0.27;
                let actor = if rng.next_f32() < 0.5 { "kaito" } else { "ren" };
                let acao = acoes[(rng.next_u64() as usize) % acoes.len()];
                let vx = rng.range(-420.0, 420.0);
                let extra = match rng.next_u64() % 6 {
                    0 => format!(
                        r#","destruction":{{"kind":"Blast","x":{:.0},"y":300,"radius":260,"force":{:.2}}}"#,
                        rng.range(60.0, 580.0),
                        rng.range(0.5, 4.0)
                    ),
                    1 => format!(
                        r#","physics":{{"kind":"SpawnCrate","x":{:.0},"vx":{:.0},"vy":-200}}"#,
                        rng.range(80.0, 560.0),
                        rng.range(-300.0, 300.0)
                    ),
                    2 => format!(
                        r#","projectile":{{"kind":"Fire","vx":{:.0},"vy":{:.0},"force":2.0}}"#,
                        rng.range(-900.0, 900.0),
                        rng.range(-500.0, 100.0)
                    ),
                    3 => format!(
                        r#","environment":{{"kind":"Ice","x":{:.0},"width":320,"depth":40}}"#,
                        rng.range(160.0, 480.0)
                    ),
                    4 => format!(
                        r#","prop":{{"kind":"SpawnTrashCan","x":{:.0},"dir":1}}"#,
                        rng.range(60.0, 580.0)
                    ),
                    _ => String::new(),
                };
                let json = format!(
                    r#"{{"time":{t},"actor":"{actor}","action":"{acao}","move_vx":{vx:.0},"move_vy":-160{extra}}}"#
                );
                events.push(
                    serde_json::from_str::<ScriptEvent>(&json)
                        .unwrap_or_else(|e| panic!("caso {caso} evento {i}: {e} ({json})")),
                );
            }
            script.events = events;
            script
                .validate()
                .unwrap_or_else(|e| panic!("caso {caso}: {e}"));
            let mut sim = EpisodeSimulation::new(&script).unwrap();
            sim.seek(3.9);
            for a in sim.actors() {
                assert!(
                    a.pos.x.is_finite()
                        && a.pos.y.is_finite()
                        && a.vel.x.is_finite()
                        && a.vel.y.is_finite()
                        && a.hp.is_finite(),
                    "caso {caso}: estado não finito em {}: pos={:?} vel={:?} hp={}",
                    a.config.id,
                    a.pos,
                    a.vel,
                    a.hp
                );
            }
            // Estado exato em todos os casos; hash de frame (caro em
            // debug) nos 4 primeiros, que já provam o pixel igual.
            let estado: Vec<(f32, f32, f32)> = sim
                .actors()
                .iter()
                .map(|a| (a.pos.x, a.pos.y, a.hp))
                .collect();
            let h1 = (caso < 4).then(|| hash_frame(&sim));
            sim.seek(0.0);
            sim.seek(3.9);
            for (a, e) in sim.actors().iter().zip(&estado) {
                assert_eq!((a.pos.x, a.pos.y, a.hp), *e, "caso {caso}: seek diverge");
            }
            if let Some(h1) = h1 {
                assert_eq!(h1, hash_frame(&sim), "caso {caso}: frame diverge");
            }
        }
    }

    #[test]
    fn test_todas_as_acoes_renderizam_sem_panic() {
        // Item 13: episódio sintético com TODAS as ações do rig.
        let acoes = [
            Action::Idle,
            Action::Walk,
            Action::Run,
            Action::Jump,
            Action::Punch,
            Action::Kick,
            Action::Dodge,
            Action::HitReact,
            Action::PowerUp,
            Action::Sit,
            Action::Wave,
            Action::Crouch,
            Action::Build,
            Action::Drive,
            Action::KnockedOut,
            Action::Grab,
            Action::Carry,
            Action::Throw,
            Action::Blast,
            Action::Shield,
            Action::Climb,
        ];
        let mut script = EpisodeScript::demo();
        script.width = 640;
        script.height = 360;
        script.duration = acoes.len() as f32 * 0.5 + 0.5;
        script.actors[0].x = 200.0;
        script.actors[1].x = 440.0;
        script.events = acoes
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let mut e = ev(i as f32 * 0.5, "kaito", *a, 120.0, None);
                e.move_vy = Some(-180.0);
                e
            })
            .collect();
        let mut sim = EpisodeSimulation::new(&script).unwrap();
        for i in 0..acoes.len() {
            sim.seek(i as f32 * 0.5 + 0.25);
            let _ = hash_frame(&sim);
            assert!(sim.actors()[0].pos.x.is_finite());
        }
    }
}
