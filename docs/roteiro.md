# Roteiro de episódio (JSON/TOML)

Um episódio é um arquivo `.json` ou `.toml` com a mesma estrutura.
Ele é lido por `anime-studio render --script episodio.json` e pela GUI.
Campos desconhecidos são ignorados pelo parser; campos obrigatórios
faltando ou valores inválidos falham com mensagem em português antes
de renderizar.

Regra geral de presets: **campo explícito no roteiro vence o preset**;
o preset só preenche o que estiver ausente.

## Episódio

| Campo | Tipo | Obrigatório | Padrão | Descrição |
|---|---|---|---|---|
| `title` | texto | sim | — | Título do episódio. |
| `width` | inteiro | sim | — | Largura em pixels. Deve ser maior que zero e **par** (H.264/yuv420p). |
| `height` | inteiro | sim | — | Altura em pixels. Deve ser maior que zero e **par**. |
| `fps` | inteiro | sim | — | Quadros por segundo, de 1 a 120. O demo usa 24. |
| `duration` | número | sim | — | Duração em segundos, maior que zero e até 3600. |
| `actors` | lista | sim | — | Atores do episódio (ver abaixo). |
| `events` | lista | sim | — | Eventos da timeline (ver abaixo). |
| `catalog_dir` | texto | não | `"catalogs"` | Pasta dos catálogos, relativa ao diretório de trabalho ou absoluta. |
| `scenario_preset` | texto | não | — | ID da categoria `scenarios` (ex.: `"s000480"`). Muda céu, chuva, brasas, estrelas, neblina e chão. |
| `building_preset` | texto | não | — | ID da categoria `buildings` (ex.: `"bd000025"`). Escala altura/largura e resistência dos prédios destrutíveis. |
| `destruction_preset` | texto | não | — | ID da categoria `destruction_physics` (ex.: `"dp000050"`). Manda em força, quantidade de escombros e tremor da destruição. |
| `allow_voice_reuse` | bool | não | `false` | Permite dois atores com a mesma identidade de voz. Sem isso, voz repetida é erro. |
| `tts_command` | texto | não | — | Comando TTS externo com `{text} {out} {voice} {rate} {pitch}`, executado sem shell. Sem ele vale `ANIME_TTS_COMMAND` e, por fim, o SAPI do Windows. |
| `bgm_enabled` | bool | não | `true` | Liga/desliga a BGM procedural. |
| `bgm_volume` | número | não | `0.75` | Volume da BGM na mixagem. |
| `rain_enabled` | bool | não | `true` | Chuva do ambiente da BGM e chuva visual quando não há `scenario_preset` mandando no clima. |
| `sfx_volume` | número | não | `0.85` | Volume dos efeitos sonoros. |
| `voice_volume` | número | não | `1.0` | Volume das vozes. |

## Ator (`actors[]`)

Obrigatórios: `id`, `x` e `facing`. Todo o resto é opcional e pode vir
de preset ou do padrão histórico.

| Campo | Tipo | Padrão se ausente | Descrição |
|---|---|---|---|
| `id` | texto | — (obrigatório) | Identificador único, não vazio. Eventos referenciam este ID. |
| `x` | número | — (obrigatório) | Posição horizontal inicial em pixels do roteiro. O chão é 80% da altura. |
| `facing` | número | — (obrigatório) | Direção inicial: `1` para a direita, `-1` para a esquerda. |
| `name` | texto | preset ou o próprio `id` | Nome de exibição. |
| `style` | `"AnimeShonen"` ou `"Cartoon2D"` | preset ou `AnimeShonen` | Estilo visual do personagem vetorial. |
| `has_cape` | bool | preset ou `false` | Capa com física Verlet. |
| `dsp` | objeto | preset de voz ou neutro | DSP da voz: `pitch_ratio` (1.0), `drive` (0.0), `echo_delay_ms` (0.0), `echo_mix` (0.0), `gain` (1.0). Ao informar, informe os cinco campos. |
| `primary_color` | `[r,g,b]` 0–255 | preset ou `[230,75,45]` | Cor principal da roupa. |
| `secondary_color` | `[r,g,b]` | preset ou `[35,55,110]` | Cor secundária. |
| `hair_color` | `[r,g,b]` | preset ou `[28,32,54]` | Cor do cabelo. |
| `skin_color` | `[r,g,b]` | preset ou `[245,206,178]` | Cor da pele. |
| `aura_color` | `[r,g,b]` | preset ou `[80,195,255]` | Cor da aura. |
| `height_scale` | número | preset ou `1.0` | Escala de altura do personagem. |
| `character_preset` | texto | — | ID da categoria `characters` (ex.: `"c000001"`). Preenche nome/cores/altura e traz a voz travada 1:1 do personagem. |
| `voice_preset` | texto | — | ID da categoria `voices` (ex.: `"v000050"`). Preenche o DSP e a identidade de voz. |
| `tts_voice` | texto | voz do preset | Nome para o placeholder `{voice}` do `tts_command` (Kokoro: `"alex"`, `"dora"`, `"santa"`; voz antiga do Piper é convertida). |
| `sprite_dir` | texto ou `null` | — | Pasta de PNGs do personagem (ver README, seção de sprites). Arquivo ausente é ignorado; PNG inválido gera aviso nomeado. |

## Evento (`events[]`)

Obrigatórios: `time` e `actor`. A ação vem de `action`, senão do
`animation_preset`, senão `Idle`.

| Campo | Tipo | Descrição |
|---|---|---|
| `time` | número | Segundo em que o evento dispara. Deve ser `>= 0` e `< duration`. |
| `actor` | texto | `id` de um ator existente. |
| `action` | texto | Uma das 21 ações: `Idle`, `Walk`, `Run`, `Jump`, `Punch`, `Kick`, `Dodge`, `HitReact`, `PowerUp`, `Sit`, `Wave`, `Crouch`, `Build` (pedreiro martelando/assentando tijolo, com martelo e tijolo nas mãos), `Drive` (sentado ao volante), `KnockedOut` (caído de KO, normalmente disparado pelo dano), `Grab` (abaixa e estica as mãos para pegar objeto físico), `Carry` (parado segurando o objeto com as duas mãos, peso inclinando o tronco) e `Throw` (arma o braço e arremessa) `Blast` (carrega nas duas mãos e dispara energia para a frente), `Shield` (braços cruzados segurando a bolha de escudo que reflete projéteis; dura até trocar) e `Climb` (escala parede/fachada com mãos e pés alternados; `move_vy` manda a velocidade — negativo sobe, positivo desce, 0 segura parado na parede; gravidade suspensa enquanto escala, descer até o chão pousa de pé e trocar de ação no alto solta a parede e cai). Golpe que lança gira o corpo inteiro no ar (ragdoll com inércia, KO gira mais) e rajada forte de vento arrasta/inclina quem está parado. Andar/correr carregando usa `Walk`/`Run` — as mãos seguram o objeto igual, com a velocidade freada pelo peso. Ações temporais (soco, chute etc.) voltam sozinhas para `Idle`; `Walk`/`Run`/`Sit` duram até o próximo evento do ator. |
| `animation_preset` | texto | ID da categoria `animations` (ex.: `"a000004"`). Preenche ação, `move_vx`, câmera, linhas de velocidade e flash do que o evento não definir. |
| `move_vx` | número | Velocidade horizontal em px/s. Sem ele, `Run`/`Walk` usam a velocidade automática na direção do ator. |
| `move_vy` | número | Velocidade vertical em px/s na ação `Climb` (negativo sobe a parede, positivo desce; válido −600..600). Fora do `Climb`, ignorado. |
| `say` | texto ou `null` | Fala do ator. Vira legenda sincronizada e, com TTS ligado e sem `wav_path`, é sintetizada. |
| `wav_path` | texto ou `null` | WAV da fala, relativo ao diretório de trabalho. Tem prioridade sobre o TTS. Falha ao carregar gera aviso nomeado e o episódio segue sem aquela fala. |
| `sfx` | texto ou `null` | Efeito procedural: `Footstep`, `Whoosh`, `PunchImpact`, `PowerAura` ou `Explosion`. |
| `speed_lines` | número ou `null` | Intensidade das linhas de velocidade. |
| `impact_flash` | número ou `null` | Intensidade do flash de impacto (também dispara shake e hitstop). |
| `camera` | texto ou `null` | `Wide`, `CloseUp` ou `ImpactZoom`. |
| `camera_orbit` | número ou `null` | Órbita suave da câmera -1 a 1: giro ao redor da cena, planos em parallax contrário (fundo anda pouco, primeiro plano anda muito), volume 2.5D. Fora de -1..1 é erro nomeado. |
| `world_3d` | booleano (campo do episódio) | Cenário 3D de verdade (rodada 29): malha em perspectiva real (terreno/rua/prédios/casa/rio com volume, câmera livre pela órbita, luz/sombra por face) com personagem anime 2D dentro na escala do plano. Rio/lago só em terreno escavado, sem asfalto embaixo. Objetos/carro/props também em malha 3D, interior 3D completo entrando pela porta com a câmera acompanhando sem corte, motorista sentado dentro da cabine atrás do vidro com reflexo, sombra suave em camadas, reflexo na água/vidro, destruição 3D andar por andar com escombros caixas girando em profundidade física e física 3D (corpos Vec3 caindo/quicando/rolando em profundidade, colisão com prédio/casa/carro). Sem GPU no render offline, rasterizador 3D por software. Padrão: desligado. |
| `destruction` | objeto ou `null` | Destrói o cenário neste evento: `kind` (`Blast`, `Explosion` ou `Collapse`), `x`/`y` opcionais (sem eles vale a posição do ator), `radius` (padrão 320) e `force` (padrão 2,2). Prédios têm integridade por andar e desabam em cadeia virando escombros físicos; postes tombam, carros amassam, explosão perto do chão abre cratera. Soco/chute também danificam o cenário, e pouso pesado escava cratera pequena. |
| `sky` | objeto ou `null` | Evento do céu vivo: `kind` (`DissipateCloud` rasga/dissipa as nuvens no ponto — sem `x`/`y` mira a nuvem viva mais perto do ator; `Lightning` solta o raio da tempestade), `x`/`y` opcionais, `radius` (padrão 320) e `force` (padrão 2,2). Nuvens vivem em subcamadas com parallax próprio e vento; nuvem de tempestade dissipada para a chuva proporcionalmente e, atingida forte, solta raio. Nuvem se reforma devagar (~50 s). Explosão alta (`destruction`) também rasga nuvens. |
| `cosmos` | objeto ou `null` | Evento cósmico: `kind` (`LaunchToSpace` sobe rua→nuvens→estratosfera→espaço sem corte — céu escurece, ar rareia, gravidade cai e atores flutuam; `DestroyMoon` racha/quebra a Lua com fragmentos em órbita, força ~2,5 quebra inteira; `DestroySun` fere o Sol — coroa com labaredas violentas, fissuras, plasma arrancado, luz da cena cai, força ~3,4 explode; `Supernova` explode o Sol garantido — flash, onda de choque/calor empurrando atores/escombros/asteroides, resto apagado e mundo escuro para sempre, inclusive ao voltar à Terra; `ReigniteSun` reacende o Sol apagado/ferido — plasma puxado de volta, integridade sobe com o tempo e a luz retorna como amanhecer (golpe novo cancela a cura); `MeteorShower` asteroides com rastro; `ReturnToEarth` desce e a gravidade/chão voltam) e `force` (padrão 2,2, válido 0–12). Seek para trás reconstrói altitude, Lua e Sol. |
| `construction` | objeto ou `null` | Construção/interior: `kind` (`BuildHouse` levanta a casa etapa a etapa — fundação, tijolo a tijolo com argamassa e vãos de porta/janela, vigas, telhas fileira a fileira, porta/vidros/pintura — com betoneira girando, carrinho, pilha de tijolos diminuindo e andaime; `BuildWallByHand` parede MANUAL do pedreiro: o ator do evento anda até a pilha, pega o tijolo com as mãos, carrega, pega argamassa com a colher, passa na fileira, assenta o tijolo onde ele está, bate de leve e confere o nível com linha-guia — a parede só sobe onde ele assentou, nada de poder; em `BuildWallByHand`, `seconds` é o ritmo por tijolo (acelerável, ex. 1,9), `x` é o centro da parede e `rows` (0–12) são fileiras já assentadas antes da cena — parede alta pede andaime com escada/tablado, carrinho de mão a cada 3 tijolos e pausa para água quando o cansaço bate; `EnterHouse` abre a porta e a fachada some em corte transversal revelando interior mobiliado e aceso — sala com sofá/TV/abajur, cozinha com geladeira/fogão/mesa; `ExitHouse` fecha), `x` opcional (centro da casa; sem ele vale o ator) e `seconds` (duração da obra, padrão 14, válido 0–120). A casa pronta é destrutível: `destruction` e soco/chute quebram tijolos/telhas, que caem como peças físicas. Seek para trás desfaz a obra. |
| `vehicle` | objeto ou `null` | Carro dirigível com física completa: `kind` (`SpawnCar` estaciona o carro em `x` — sem ele vale o ator; `EnterCar` o ator entra, primeiro motorista e segundo passageiro, porta abrindo e ocupantes visíveis pelo vidro; `Drive` acelerador `throttle` -1..=1, negativo é ré e a frente vira; `Brake` freio forte com derrapagem e marcas de pneu; `Honk` buzina com anéis; `ExitCar` sai para o chão). Motor com curva de torque, suspensão com molas e arfagem, rodas girando pela distância, farol com cone de luz, luz de freio. O carro é destrutível: `destruction` lança/amassa/racha o vidro e soco/chute amassam a lataria; motor danificado solta fumaça. Ação `Drive` senta o ator ao volante. Seek para trás desfaz a direção e o dano. |
| `health` | objeto ou `null` | Saúde do ator (item 12): `kind` (`Damage` tira HP, `Heal` devolve HP sem acordar KO, `Revive` levanta do KO com esse HP) e `amount` em pontos de HP (padrão 20, válido 0–1000; máximo 100). Dano automático: soco 12 HP, chute 22 HP, explosão proporcional a força/distância, queda acima de 950 px/s machuca; `Dodge` no instante do golpe esquiva sem apanhar e quem está em KO não apanha mais. Reação/empurrão proporcionais, hematoma na bochecha, barra de HP acima da cabeça (verde/amarela/vermelha), HP zerado derruba caído com estrelas por ~4,5 s e acorda com 30% (ou antes via `Revive`); sem apanhar por 3 s regenera devagar e `PowerUp` cura rápido. Seek para trás desfaz dano/KO. |
| `rocket` | objeto ou `null` | Foguete espacial físico e destrutível (E5): `kind` (`SpawnRocket` estaciona em `x` — sem ele vale o ator; `EnterRocket` o ator entra, primeiro piloto e segundo passageiro, escotilha abrindo e os dois visíveis nas janelas redondas da cápsula; `Ignite` ignição/decolagem com `throttle` 0..=1, da rua ou da Lua, com chama, fumaça e propulsão vencendo a gravidade — a altitude do cosmos sobe junto sem corte, o ar rareia e a gravidade cai; `Thrust` acelerador + inclinação `tilt` -1,2..=1,2 em voo; `Maneuver` impulso de manobra no espaço com `force` (0–12) e giro `tilt`, inércia conservada sem ar; `LandMoon` pouso guiado na Lua — ela se aproxima e vira superfície onde o foguete pousa e os atores pisam com gravidade lunar 0,16; `LandEarth` retorno guiado, desce a altitude e pousa suave na plataforma de origem; `ExitRocket` sai para a rua, para a superfície lunar ou flutuando). O pouso é um controlador PD de verdade (inclina para frear na horizontal, modula o acelerador na vertical); toque forte amassa/racha o vidro e queda brutal quebra. O foguete é destrutível: `destruction` e soco/chute amassam, racham o vidro e, zerando a integridade (explosão força ~3 em cima), quebram o foguete em pedaços físicos com massa/rotação/quique; motor danificado perde força e solta fumaça; ocupantes são ejetados se ele explodir. Ações `Drive`/`Sit` sentam piloto/passageiro. Seek para trás desfaz voo, pouso e dano. |

| `physics` | objeto ou `null` | Objetos físicos da rua (P1/P5, núcleo de corpos rígidos): `kind` (`SpawnCrate` caixa de madeira empilhável que racha e quebra em tábuas; `SpawnBarrel` barril pesado — vermelho é tanque explosivo e detona em cadeia; `SpawnBall` bola que quica perdendo altura e rola girando as faixas; `SpawnPlank` tábua; `SpawnStack` pirâmide de caixas com `count` andares 1–6; `Impulse` onda radial no ponto com `radius`/`force` 0–12; `Clear` remove tudo; `Grab` o ator do evento agarra o objeto livre mais perto da frente dele — ou do ponto `x`/`y`, se dado — e passa a carregá-lo nas mãos: longe demais não agarra, quem já carrega não agarra outro e objeto na mão não cai, não colide e não é arrancado por golpe/explosão; `Throw` arremessa o objeto carregado com velocidade ∝ `force`/massa na direção `vx`/`vy` — sem eles, para a frente e para cima no facing do ator — com giro proporcional (bola leve voa longe, barril pesado mal sai da mão com a mesma força); `Drop` solta o objeto, que cai com a gravidade herdando um pouco do embalo; apanhar (`HitReact`) ou cair em KO também faz a mão abrir e largar o objeto), `x`/`y` opcionais (sem eles nasce na frente do ator, apoiado no chão; `y` alto = cai de verdade), `vx`/`vy` velocidade inicial em px/s (±3000). Cada corpo tem massa, inércia, momento linear/angular, restituição e atrito estático/dinâmico próprios, passo fixo de 240 Hz independente do fps e dormência quando assenta (pilha para de tremer). Soco/chute lançam girando, explosão (`destruction`) joga conforme a massa (leve voa mais que pesado) e o ator correndo empurra o que está no caminho. A gravidade segue o lugar: rua 1, Lua 0,16, espaço ~0. O peso carregado freia Walk/Run (bola 0,85×, caixa 0,67×, barril 0,56×), inclina o tronco, abaixa o quadril e encurta o pulo. Seek para trás desfaz pilha, quebra, explosão e agarrão. |

| `projectile` | objeto ou `null` | Projéteis e escudo de energia (P6): `kind` (`Fire` dispara uma esfera das mãos do ator na cor da aura dele, direção `vx`/`vy` em px/s — sem eles, para a frente no facing com arco leve; `Volley` rajada em leque com `count` esferas 1–12 e força dividida; `Shield` liga a bolha de escudo do ator; `DropShield` desliga), `force` 0–12 (padrão 2,2: manda em dano — força 2 ≈ soco, força 3 ≈ 19 HP —, impulso e gasto do escudo). A esfera voa com trajetória curvada pela gravidade do lugar (rua curva, Lua curva pouco, espaço vai reto), rastro brilhante, ricochete no chão/paredes perdendo energia (3 ricochetes; depois explode empurrando objetos perto), acerta personagem com dano/empurrão proporcionais (`Dodge` deixa atravessar, KO não apanha, quem atirou é imune no instante do tiro), bate em objeto físico com impulso de verdade (caixa voa/gira, barril pode detonar em cadeia) e o escudo REFLETE a esfera de volta para quem atirou com leve ganho de velocidade, gastando integridade ∝ força até quebrar com clarão (integridade visível nos segmentos do anel; regenera devagar ligado e mais rápido desligado). Passo fixo de 240 Hz determinístico; seek para trás desfaz tiro, reflexão e quebra. |

| `environment` | objeto ou `null` | Terreno vivo (P7/P8): `kind` (`Water` lagoa com empuxo e respingo; `Ice` placa de gelo escorregadia que racha e quebra; `Mud` lamaçal que prende e afunda; `Bridge` ponte de madeira em arco sobre o rio (tablado/corrimão/pilares, travessia seca sem correnteza nos pés, destrutível; `depth` = altura do arco); `Waterfall` cachoeira com penhasco, cortina caindo, bacia com espuma/névoa e `flow` como força da queda (quem entra embaixo é empurrado para baixo e para fora, objeto boiando é levado pela saída da bacia); `River` rio com leito/margem de pedra e capim, plano de superfície em perspectiva, pedras com espuma a jusante e correnteza `flow` (px/s com sinal, ±420, padrão 165) que leva objeto boiando rio abaixo e empurra/arrasta quem atravessa, com água na altura da profundidade; `Clear` remove as zonas), `x` opcional (centro da zona; sem ele vale o ator), `width` 120–1600 (padrão 440) e `depth` 10–150 (padrão 70: superfície da água e afundamento da lama). O terreno manda na física de personagem e objeto: no gelo acelera/freia deslizando sem tração e o knockback atravessa a placa; na lama a velocidade é cortada (~0,38×), o corpo afunda e o pulo fica pesado; na água anda submerso devagar, a queda amortece com arrasto/empuxo e caixa/bola/tábua boiam conforme o material (barril cheio mal boia). Entrar correndo e pousar levantam respingo com ondulações e gotas; golpe/explosão no terreno danifica a zona — gelo racha proporcional e quebra sumindo em cacos (e recongela devagar se ninguém bater), água espirra e baixa voltando ao nível, lama espirra e aprofunda. Zona nova no mesmo lugar substitui a antiga; seek para trás desfaz terreno e dano. Lago/rio/lama/cachoeira NUNCA ficam sobre o asfalto: nascem em terreno natural escavado com margem de terra/grama/pedra e transição saindo da calçada (máscara de material asfalto/calçada/grama/terra/leito/pedra); a rua continua rua dos dois lados. |
| `depth` | número 0–1 ou `null` | Plano de profundidade do personagem (K3), no ator (inicial) e no evento (alvo): 0 fundo (menor, pisa mais alto, névoa/desfoque), 0,5 plano histórico, 1 frente (maior, pisa mais baixo). A troca é suave andando, a ordem de desenho segue o plano e o seek desfaz. |

| `rope` | objeto ou `null` | Cordas, correntes e plataformas móveis/quebráveis (P9/P8): `kind` (`SpawnRope` corda pendurada na âncora `x`/`y` — sem eles acima do ator — com `length` 80–560 e peso `force`×10 kg na ponta; `SpawnChain` corrente de elos, pesada, vento quase não mexe e golpe comum não rompe; `SpawnPlatform` plataforma centrada em `x`/`y`, largura `length`, vai-e-vem de `range` 0–420 px a `speed` 0–420 px/s, `vertical: true` vira elevador; `Swing` empurra o balanço da corda mais perto do ponto `x`/`y` com `force` com sinal; `Cut` corta a corda mais perto do ponto e o peso despenca; `BreakPlatform` quebra a plataforma mais perto do ponto, que cai girando; `Clear` remove tudo). Corda/corrente são Verlet de verdade (subpassos de 240 Hz, período do pêndulo sai do comprimento, peso maior balança menos, vento empurra a corda mais que a corrente, colisão com chão e plataforma sem atravessar); peso balançando rápido empurra personagem no caminho e lança objeto físico (derruba pilha de caixas). Plataforma carrega quem está em cima (suporte injetado no rig), pular de baixo atravessa, sair da borda cai, carga contínua racha devagar e golpe/explosão racham/quebram. Seek para trás desfaz balanço, corte e quebra. |
| `prop` | objeto ou `null` | Objetos de rua vivos (P5): `kind` (`SpawnHydrant` hidrante em `x`; `SpawnTrafficLight` semáforo que cicla verde/amarelo/vermelho sozinho; `SpawnStreetLamp` poste de luz que nasce aceso com cone no chão; `SpawnSign` placa de PARE; `SpawnTrashCan` lixeira; `SpawnTree` árvore; `Toggle` interage com o objeto mais perto de `x` — sem `x` vale o ator; `Clear` remove tudo) e `dir` 1/-1 (lado que o objeto encara: jato, braço do poste, queda). Toggle abre/fecha o jato do hidrante (empurra personagem e objeto no arco, poça no chão), acende/apaga o poste, avança o semáforo, gira a placa no poste, tomba a lixeira espalhando lixo (de novo levanta, o lixo fica) e sacode a árvore soltando folha. Golpe/explosão fere com integridade própria por objeto: poste pisca e apaga, semáforo pisca, hidrante vaza e estourado vira chafariz, placa/lixeira/poste/árvore tombam e deitam no chão com quique, árvore solta folha e cai inteira. Vento balança copa/placa e carrega folha/gota. Seek para trás desfaz jato, tombo e quebra. |

## Validação e voz única

Antes de renderizar (e ao abrir na GUI), o roteiro é validado:

- `width` par 16–3840, `height` par 16–2160, `fps` 1–120,
  `duration` até 3600s, 1–64 atores, até 20000 eventos,
  volumes 0–2; valor extremo/NaN é rejeitado com erro nomeando
  o campo (nunca panic/OOM). Ator pode nascer fora da tela.
- `id` de ator não vazio e sem duplicidade.
- Todo evento referencia um ator existente e tem `time` dentro do
  episódio.
- **Voz única por personagem:** a identidade de voz de cada ator é
  resolvida nesta ordem — `voice_preset` explícito, voz travada do
  `character_preset` (`character_voice_lock.json`), o próprio
  `character_preset`, o `wav_path` usado nos eventos dele, ou DSP+nome.
  Dois atores com a mesma identidade é erro, salvo
  `"allow_voice_reuse": true`. Preset/categoria/ID inexistente também
  falha antes de renderizar, com mensagem nomeada.

Ordem da fala no render: `wav_path` → `tts_command`/`ANIME_TTS_COMMAND`
→ SAPI do Windows (voz pt-* do gênero do preset, rate do preset) →
aviso nomeado sem voz. Nunca silêncio sem aviso. A legenda usa a
duração real da voz quando há áudio; sem áudio, estima pelo tamanho
do texto.

Áudio do episódio (rodada 13): trilha **estéreo** — voz e SFX saem
com pan pela posição do ator na tela no instante do evento (quem
anda leva a voz junto; limites ±0,65 na voz e ±0,8 no SFX). O BGM
sofre **ducking**: abaixa para 35% durante cada fala e volta suave
depois. O `pitch_ratio` do DSP muda o tom **sem mudar a duração**
(reamostragem + time-stretch WSOLA), então legenda e boca não
dessincronizam. A boca segue o lip-sync de 8 visemas
(Closed/A/E/I/O/U/MBP/FV) analisado da voz real. Masterização
final: pico normalizado para 0,89 e fade de 10 ms nas pontas.

## Exemplo mínimo funcional

```json
{
  "title": "Teste mínimo",
  "width": 1280,
  "height": 720,
  "fps": 24,
  "duration": 4.0,
  "actors": [
    { "id": "kaito", "x": 320, "facing": 1 },
    { "id": "ren", "x": 940, "facing": -1 }
  ],
  "events": [
    { "time": 0.2, "actor": "kaito", "action": "Wave", "say": "Olá!" },
    { "time": 1.2, "actor": "ren", "action": "Run" },
    { "time": 2.2, "actor": "ren", "action": "Punch", "sfx": "PunchImpact", "camera": "ImpactZoom" }
  ]
}
```

## Exemplo com presets e Kokoro

```json
{
  "title": "Presets e Piper",
  "width": 1280,
  "height": 720,
  "fps": 24,
  "duration": 8.0,
  "catalog_dir": "catalogs",
  "scenario_preset": "s000480",
  "tts_command": "/caminho/kokoro-fala.sh {voice} {text} {out}",
  "actors": [
    { "id": "kaito", "x": 320, "facing": 1, "character_preset": "c000001", "tts_voice": "alex" },
    { "id": "ren", "x": 940, "facing": -1, "character_preset": "c001234", "tts_voice": "santa" }
  ],
  "events": [
    { "time": 0.3, "actor": "kaito", "animation_preset": "a000008", "say": "Eu sou o Kaito e esta é a minha voz do Kokoro." },
    { "time": 3.5, "actor": "ren", "action": "Wave", "say": "E eu falo com outra voz, só minha." }
  ]
}
```

`kokoro-fala.sh <voz> <texto> <saida.wav>` chama o Kokoro local
(alex/dora/santa, 24 kHz). Sem `tts_command`, o motor procura o
wrapper em `~/workspace/tools/kokoro-fala.sh` e o usa como padrão.
Os modelos de
voz ficam fora do repositório e têm licença própria — confira a
licença de cada voz antes de uso comercial.

## Performance do render

- O render MP4 desenha os quadros em paralelo (um por núcleo, teto
  8) a partir de fotografias da simulação sequencial; a escrita
  para o FFmpeg segue em ordem e o resultado é pixel idêntico ao
  sequencial. `ANIME_RENDER_THREADS=1` força o caminho sequencial
  (útil para depurar); valores maiores que os núcleos raramente
  ajudam.
- `ANIME_PROFILE=1` imprime no stderr o tempo de
  simulação/desenho/escrita por quadro e o desenho aberto por
  seção (céu/rua, prédios, casa/terreno/rua-viva, personagens,
  partículas/clima, zoom, pós, legenda).
- Benchmark sem FFmpeg/TTS:
  `cargo run --release --example bench_render -- roteiro.json [quadros] [repetições]`
  imprime ms/quadro e um checksum do último quadro.
