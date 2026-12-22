# Changelog

## Não lançado — rodadas noturnas de melhoria (21→22/12/2026)

### Rodada 34 — Capa de pano (malha), rosto com detalhe e GUI com desfazer

- Tecido como malha de verdade: novo `ClothMesh` no núcleo
  (grade Verlet 7×8, restrições estruturais e de cisalhamento,
  fileira de cima presa nos dois ombros, vento/gravidade/colisão
  com corpo e chão, área do pano preservada em teste). A capa é
  desenhada quadrícula a quadrícula, cada uma sombreada pela
  orientação dela — a dobra é a grade ondulando.
- Realismo de rosto/cabelo: sombra suave sob a mandíbula, volume
  da maçã do rosto, ponte do nariz com brilho e narina, lábio
  inferior com cor e fios de cabelo soltos nas pontas das mechas
  com balanço determinístico.
- GUI (item 15): histórico de edição com desfazer/refazer por
  snapshot e debounce, atalhos (Ctrl+Z/Y/S/D/E, Espaço, setas,
  Home, Delete), duplicar ator, novo evento no tempo do preview
  e timeline clicável por ator com playhead.
- Testes: 216 → 220 verdes, clippy zero e fmt limpo. Episódio
  rodada-34 (46s, Kokoro alex/santa).

### Rodada 33 — Os dois juntos no interior, subsolo e detalhe de roupa/cabelo

- Entrada dos dois no interior corrigida: câmera do interior mais
  recuada e aberta (casa e os dois personagens inteiros no quadro,
  ninguém cortado na borda) e plano z do personagem deslizando
  suave da rua para o interior ao se aproximar da casa, sem o
  pulo binário dentro/fora que cortava quem ainda estava fora.
- Chão/rua destrutível 3D até o subsolo: cratera vira buraco com
  parede de terra/pedra em estratos, fundo escuro, placas de
  asfalto quebradas inclinadas na borda e cano rompido na parede;
  segmentos de asfalto/grama somem na boca do buraco. Física 3D
  com tigela no terreno: corpo rola para dentro, assenta no fundo
  e acorda caindo quando o chão abre embaixo dele.
- Realismo visível: dobras da capa seguindo a cadeia Verlet do
  tecido, fios de cabelo em curva com brilho em arco, zíper com
  dentes e bolsos com aba na jaqueta.
- Testes: 213 → 216 verdes, clippy zero e fmt limpo. Episódio
  rodada-33 (48s, Kokoro alex/santa).

### Rodada 32 — Clippy zerado, fmt e presets do catálogo em uso

- Item 16 fechado: `cargo clippy --workspace --all-targets` saiu
  de 33 warnings para zero (correções reais de clamp, closures,
  `is_multiple_of`, chunks e tipos; `too_many_arguments` só nos
  helpers internos de desenho/malha, com `allow` justificado no
  código) e `cargo fmt` aplicado no workspace inteiro.
- CI ganhou gate: `cargo fmt --check` e clippy com `-D warnings`
  antes dos testes — warning novo quebra o build.
- Item 18: episódio de prova com presets novos em uso de verdade —
  `scenario_preset` s000001 (Alvorada/Limpo) mandando no clima e
  `animation_preset` a000010 (Wave) e a000008 (PowerUp) mandando
  na ação dos eventos sem ação explícita, somados aos presets de
  prédio/destruição que já estavam no roteiro.
- Testes: 213 verdes sem warnings. Episódio rodada-32 (60s,
  Kokoro alex/santa).

### Rodada 31 — Motorista no vidro, interior pela porta e destruição 3D

- Motorista/passageiro sentam DENTRO da cabine no mundo 3D: altura
  do assento respeitada no billboard e camada de vidro translúcido
  com reflexo diagonal, colunas, volante e porta cobrindo as
  pernas desenhada por cima de quem dirige.
- Interior 3D completo entrando pela porta: porta aberta girando,
  moldura, janela com cortina, sofá, TV acesa animada, cozinha
  (bancada/geladeira/fogão), tapete, quadro, vigas e luminária;
  a câmera acompanha a entrada e entra junto, sem corte, e quem
  está dentro desenha no plano do interior.
- Material/luz: sombra projetada suave em 3 camadas (penumbra),
  reflexo do Sol cintilando e prédios refletidos tremendo na
  água, reflexo diagonal no vidro de janela e da cabine.
- Destruição 3D: prédio andar por andar (andar caído vira laje
  exposta, andar ferido rachado e encolhido, inclinação do dano,
  vergalhões), ruína baixa, crateras em anéis de terra e
  escombros como caixas 3D girando com profundidade física
  própria (`z`/`vel_z`: nascem no fundo, explosão joga para a
  rua, quicam e assentam espalhados em z). Desenho 2D duplicado
  de escombro/objetos desligado no `world_3d`.
- Testes: 209 → 213 verdes. Episódio rodada-31 (56s, Kokoro).

### Rodada 30 — Objetos, carro, props e física em 3D

- No mundo 3D, caixa/barril/bola/tábua, carro dirigível (cabine de
  vidro, rodas com raios girando, farol/freio, porta, marcas de
  pneu) e props (poste, semáforo, placa, hidrante, lixeira,
  árvore) agora são malha 3D com volume — o desenho 2D deles
  sobre o 3D foi desligado. Interior da casa em corte 3D (sofá,
  TV, mesa, luminária, piso de madeira) e textura de material
  (grão do asfalto, junta da calçada, manchas de grama).
- Física 3D nova (`physics3d.rs`, pedido 07h31): corpos com
  posição/velocidade Vec3, gravidade, quique e atrito no terreno,
  rolamento com giro, impulso por massa e colisão com prédio/
  casa/carro e entre corpos, passo fixo 240 Hz. No `world_3d`
  nascem bola/caixa/barril caindo e rolando em profundidade.
- Testes: 206 → 209 verdes. Episódio rodada-30 (54s, Kokoro).

### Rodada 29 — Mundo 3D com personagem anime 2D dentro

- Render 3D do cenário (`world_3d: true` no roteiro): malha com
  projeção em perspectiva real — terreno/rua/calçada/grama,
  prédios destrutíveis e casa com volume e janelas, árvores,
  rio escavado com correnteza (sem asfalto embaixo), câmera
  livre suave pela órbita, luz direcional e sombra por face,
  sombras projetadas no chão. Personagem anime 2D dentro como
  billboard na escala do plano de profundidade dele.
- Escolha declarada: sem GPU no render offline (sem /dev/dri),
  rasterizador 3D por software (`crates/anime-fx/src/scene3d.rs`);
  a mesma malha/câmera alimenta backend wgpu quando houver GPU.
- Física/roteiro/áudio/Kokoro intactos; sem `world_3d`, frame
  histórico pixel igual.
- Testes: 202 → 206 verdes. Episódio rodada-29 (52s, Kokoro).

### Rodada 29 — Personagem troca de plano de profundidade

- Plano de profundidade do personagem (`depth` 0 fundo .. 1 frente
  no ator e no evento do roteiro): escala real ao redor dos pés
  (fundo 0,68x, meio 1x, frente 1,32x), chão em fuga (fundo pisa
  mais alto, frente mais baixo), névoa e desfoque por distância no
  fundo, ordem de desenho pelo plano e barra de HP acompanhando a
  escala. Troca de plano suave (~0,45/s), seek desfaz, `depth` fora
  de 0..1 é erro nomeado.
- Testes: 202 verdes (3 novos de profundidade). Episódio
  rodada-29 (52s, Kokoro alex/santa): os dois cruzam de plano
  andando, um crescendo para a frente e o outro diminuindo no fundo.

### Rodada 28 — Cachoeira fora do asfalto, órbita, desfoque e base do mundo 3D

- Cachoeira física (`environment` kind `Waterfall`): penhasco com
  estratos e musgo, cortina com riscos caindo na velocidade da
  queda, bacia com espuma e névoa contínua; quem entra embaixo é
  empurrado para baixo e para fora, objeto boiando é levado pela
  saída da bacia.
- Correção 07h09: lago/rio/lama/cachoeira nunca sobre o asfalto —
  área natural escavada com margem de terra/grama/pedra, meio-fio
  interrompido só ali e rua intacta dos dois lados. Máscara de
  material do terreno (asfalto/calçada/grama/terra/leito/pedra):
  onde há água não existe asfalto embaixo; cratera de explosão
  mostra terra e pedra em estratos com asfalto quebrado na borda.
- Câmera em órbita suave (`camera_orbit` -1..1 no roteiro): planos
  em parallax contrário revelando volume 2.5D. Desfoque de
  profundidade no quadro: fundo e primeiro plano desfocam, plano
  dos personagens e HUD nítidos.
- Mundo 3D aprovado (07h10), etapa 1: base de coordenadas Z no
  núcleo (`Vec3`, escala de perspectiva, parallax de órbita e
  ordem de desenho por profundidade) para o render 3D do cenário
  com personagem anime 2D dentro, sem quebrar física/roteiro/áudio.
- Testes: 192 → 202. Episódio rodada-28 (50s, Kokoro alex/santa).

### Rodada 27 — Andaime, carrinho, pausa para água, ponte e realismo

- Pedreiro parte 2: parede alta pede andaime tubular com tablado,
  travessas e escada — ele sobe com tijolo/colher, assenta sobre o
  tablado e desce para buscar material (`rows` no roteiro continua
  parede de dias anteriores). Carrinho de mão empurrado a cada 3
  tijolos; cansaço acumula por tijolo (suor escorrendo, camisa
  molhada) e leva à pausa no barril de água antes de voltar.
- Ponte de madeira em arco sobre o rio (`environment` kind
  `Bridge`): tablado de pranchas, corrimão, pilares na água com
  espuma; travessia seca sem correnteza nos pés e ponte
  destrutível por golpe forte.
- Realismo de luz/material: sombra de contato elíptica em camadas
  com penumbra, faixa de luz direcional e trama do tecido na
  jaqueta, brilho úmido na testa.
- Testes: 190 → 192. Episódio rodada-27 (54s, Kokoro alex/santa).

### Rodada 26 — Pedreiro completo, rio com correnteza e névoa de profundidade

- Pedreiro de verdade (06h32): novo evento de roteiro
  `BuildWallByHand` — o ator anda até a pilha, pega o tijolo com
  as mãos, carrega, pega argamassa com a colher, passa na
  fileira, assenta onde ele está, bate de leve e confere o nível
  com linha-guia e nível de bolha. A parede só sobe onde ele
  assentou (teste prova: tempo passando sem ele andar não levanta
  tijolo). `seconds` = ritmo por tijolo, acelerável. Pilha
  diminuindo e caixa de argamassa no canteiro.
- Rio (06h12): novo terreno `River` com `flow` (px/s com sinal) —
  leito escavado, margem de pedra/capim, plano de superfície em
  perspectiva, bandas de profundidade, riscos de fluxo na
  velocidade real, pedras com espuma a jusante. A correnteza
  leva objeto boiando rio abaixo (corpos rígidos convergem para
  o fluxo) e empurra/arrasta quem atravessa, com submersão na
  altura da profundidade.
- Profundidade: névoa atmosférica entre o plano distante e os
  personagens (fundo desbota para a cor do céu perto do
  horizonte, primeiro plano nítido), somando ao `fog_density`.
- Realismo de material: tijolo com poros/grão determinísticos e
  sombra de contato nas juntas.
- Testes: 186 → 190. Episódio rodada-26 (50s, Kokoro alex/santa).

### Rodada 25 — Profundidade, resto dos bugs de camadas e pedreiro

- Bug 3 (z-order): objeto físico assentado/empilhado e escombro
  assentado desenham atrás do personagem; só carregado, mais
  perto da câmera ou voando passa na frente (`body_is_front`,
  `draw_physics_layer`, `draw_debris_layer`).
- Bug 5: véu da água com borda superior ondulada, sem retângulo.
- Bug 9: teto visual de 260 escombros; assentados menores são
  recolhidos, voando nunca some.
- Profundidade/2.5D (K3/K4 início): face lateral do prédio mais
  funda, topo em perspectiva no último andar, rua com bandas de
  luz e juntas convergindo para o ponto de fuga.
- Pedreiro (06h32): ação Build com colher triangular, argamassa
  sobre a lâmina e tijolo furado na outra mão.
- Testes: 184 → 186. Episódio rodada-25 (48s, Kokoro).

### Rodada 24 — Kokoro como TTS padrão + correção de camadas/visuais

- Migração total para o Kokoro (ordem das 06h09): sem
  `tts_command`/`ANIME_TTS_COMMAND`, o motor encontra sozinho o
  wrapper `~/workspace/tools/kokoro-fala.sh` e usa as vozes pt-BR
  alex/dora/santa (24 kHz, Apache 2.0). Voz antiga do Piper em
  roteiro (faber/cadu) vira alex/santa automaticamente quando o
  comando é Kokoro; Piper só entra se o roteiro pedir. README,
  docs do roteiro e GUI atualizados.
- Hora do dia coerente (bug 1 da auditoria das 06h06): o horário
  do preset de cenário vira `daylight` (Noite/Eclipse ~0,
  Alvorada/Crepúsculo no meio, Meio-dia 1) e Sol, Lua e estrelas
  obedecem — de dia só Sol, à noite só Lua+estrelas, na alvorada
  Sol baixo mandando e Lua pálida sumindo. Nunca os dois fortes
  juntos (teste varre a faixa inteira).
- Nuvens (bug 2): nascem inteiras dentro do quadro, presas à
  faixa do céu e dissolvem nas bordas/topo em vez de virar mancha
  cortada no canto.
- Primeiro plano (bug 4): poste/fio/folha viraram véu
  translúcido e mais fino, sem riscar personagem/casa.
- Barra de HP (bug 6): virou HUD desenhado depois de objetos e
  primeiro plano, sempre inteira e legível.
- Montanhas (bug 7): duas silhuetas com picos arredondados e
  véu de névoa no horizonte, sem triângulo chapado/faixa dura.
- Legenda (bug 8): a caixa tem o tamanho da fala — fala curta,
  caixa curta — mantendo a margem segura.
- Testes: 178 → 184.

### Rodada 23 — Performance do render (item 14)

- Medição antes: demo (6s) 9,6s de parede e episódio da rodada
  22 sem voz (58s) 101,6s, em `--release`. Perfil novo com
  `ANIME_PROFILE=1` (simulação/desenho/escrita e desenho por
  seção: céu/rua, prédios, casa/terreno, personagens, partículas,
  zoom, pós, legenda) mostrou desenho ≈ 61 ms/quadro, com prédios
  (~20) e pós-processo (~18) como gargalos; simulação é 0,1–0,2.
- Pós-processo: tabela da vinheta em cache por tamanho de quadro
  (mesmos valores bit a bit, sem sqrt/divisão por pixel por
  quadro) e álgebra enxuta por linha — pós de ~18 para ~5,4
  ms/quadro no benchmark isolado.
- Culling: prédio/cratera/prop/escombro totalmente fora do quadro
  não desenha (teste prova pixel idêntico com prédios extras fora
  da tela); polígono retangular alinhado usa o `fill_rect` rápido
  do tiny-skia; pilastras/grades/janelas/granulação agrupadas por
  cor/fase num rasterizador só (diferença ≤1 nível em bordas AA
  onde formas se encostam).
- Desenho paralelo de quadros no render MP4: a simulação avança
  em sequência fotografando cada quadro e os desenhos do lote
  rodam ao mesmo tempo (núcleos da máquina, teto 8;
  `ANIME_RENDER_THREADS=1` volta ao sequencial), escrita para o
  FFmpeg em ordem e pixel idêntico (teste snapshot × direto).
  Nesta VM de CPU compartilhada (1,5 núcleo) o ganho de parede é
  pequeno; em máquina com núcleos livres o desenho escala.
- Benchmark isolado novo:
  `cargo run --release --example bench_render -- roteiro.json`
  (ms/quadro + checksum do último quadro como impressão digital).
- Depois: demo 9,6 → 8,4s e rodada 22 sem voz 101,6 → 91,6s de
  parede mesmo com a máquina disputada; desenho isolado do trecho
  de 12s da rodada 22 em ~38 ms/quadro.
- Testes: 175 → 178.

### Rodada 22 — Fuzz determinístico + robustez (itens 13/19)

- Validação com tetos nomeados antes de alocar/renderizar:
  largura par 16–3840, altura par 16–2160, fps 1–120, duração
  até 3600s, 1–64 atores, até 20000 eventos, volumes 0–2,
  posição/direção/escala do ator, DSP de voz, `move_vx` ±3000,
  `speed_lines`/`impact_flash` 0–2 e fala até 2000 caracteres.
  Valor extremo/NaN/infinito vira erro em português nomeando o
  campo, em vez de panic, OOM ou render infinito. Ator nascendo
  fora da tela e evento no último instante continuam válidos.
- Seek com NaN/infinito não envenena mais o relógio da
  simulação (antes `clock` virava NaN e o preview congelava).
- Testes massivos: fuzz com seed fixa gerando 24 roteiros
  sintéticos que misturam 19 ações e os sistemas de destruição,
  física, projétil, terreno e objetos de rua — todos simulam
  até o fim com estado finito e seek determinístico (estado
  exato em todos, hash de frame bit a bit nos 4 primeiros);
  episódio sintético com TODAS as 21 ações do rig renderizando
  sem panic; tabela de valores extremos rejeitados.
- Testes: 172 → 175.

### Rodada 21 — Objetos de rua vivos (P5)

- Novo `crates/anime-fx/src/props.rs`: hidrante com jato em
  arco que empurra personagem e objeto físico (gotas com
  gravidade/vento, poça, vazamento quando danificado e
  chafariz descontrolado quando estoura), semáforo que cicla
  verde/amarelo/vermelho com caixinha de pedestre e pisca
  quando apanha, poste de luz com cone no chão que pisca
  conforme o dano até apagar, placa de PARE que gira no
  poste com atrito, lixeira que tomba espalhando latas/
  garrafa/papel/casca de banana (e levanta de volta) e árvore
  que balança no vento, solta folha, lasca e cai inteira.
  Tudo com integridade própria: golpe/explosão inclina,
  racha e derruba até deitar no chão com quique; passo fixo
  de 240 Hz determinístico em qualquer fps.
- Roteiro: evento `prop` (`SpawnHydrant`/`SpawnTrafficLight`/
  `SpawnStreetLamp`/`SpawnSign`/`SpawnTrashCan`/`SpawnTree`/
  `Toggle`/`Clear`, `x`/`dir` validados com erro nomeado);
  seek desfaz tudo. Docs em docs/roteiro.md.
- Coreografia conferida por sonda de posições/integridade
  segundo a segundo (probe removido depois): jato forte
  demais jogava o Ren na parede (empurrão reduzido), placa
  quebrada continuava girando (para ao quebrar), explosão
  não derrubava a árvore (falloff reforçado) e golpes
  erravam por poucos px (posições/tempos ajustados).
- Testes: 164 → 172 (ciclo do semáforo, jato empurrando,
  poste/árvore quebrando, lixeira tombando/levantando, placa
  girando/freando, hidrante virando chafariz, determinismo
  entre fps e integração no roteiro com seek/validação).

### Rodada 20 — Cordas, correntes e plataformas (P9/P8)

- Novo `crates/anime-fx/src/rope.rs`: corda e corrente Verlet
  (subpassos fixos de 240 Hz, determinístico em qualquer fps)
  com âncora e polia, peso de ferro na ponta que balança como
  pêndulo de verdade — período sai do comprimento, peso maior
  balança menos com a mesma força —, vento empurrando a corda
  mais que a corrente, colisão com chão/plataforma (pousa e se
  enrola, sem atravessar) e integridade própria: golpe fere e
  balança, corrente aguenta ~3× a corda, corte/explosão rompe
  e o peso despenca. Peso rápido no caminho empurra personagem
  e lança objeto físico (derruba pilha de caixas).
- Plataformas móveis/quebráveis: vai-e-vem senoidal horizontal
  ou vertical (elevador) com trilho do caminho, tábuas,
  ferragens, faixa de aviso e rachaduras conforme o dano.
  Quem está em cima é carregado pela velocidade dela (suporte
  `support_y`/`support_vel` injetado no rig), pular de baixo
  atravessa, sair da borda cai, carga contínua racha devagar
  até quebrar e cair girando; golpe/explosão também quebram.
- Roteiro: evento `rope` (`SpawnRope`/`SpawnChain`/
  `SpawnPlatform`/`Swing`/`Cut`/`BreakPlatform`/`Clear`,
  validado com erro nomeado); seek desfaz tudo. Docs em
  docs/roteiro.md.
- Bugs achados pela sonda de posições e corrigidos: colisão
  corda×plataforma teleportava ponto fundo para o topo e
  injetava energia (corda voava em volta da âncora); vento da
  tempestade forte demais na corda; `Cut`/`Swing` miravam o
  ator em vez do ponto `x`/`y` do roteiro; elevador descendo
  deixava o personagem caindo aos trancos; pausa entre
  batidas do peso era gasta no ar e a pilha escapava.
- Testes: 156 → 164 (pêndulo/período, não estica sob peso,
  corte derruba e corrente aguenta, plataforma carrega/
  quebra sob carga, elevador e vento, determinismo entre
  fps, rig carregado/pousa/cai da borda, integração no
  roteiro com seek e validação).

### Rodada 19 — Água, gelo e lama vivos (P7/P8)

- Novo `crates/anime-fx/src/environment.rs`: zonas de terreno
  animadas e destrutíveis — lagoa com superfície ondulando,
  cáusticas, espuma, ondulações e gotas de respingo; placa de
  gelo com facetas, brilho e rachaduras proporcionais ao dano
  (quebra em cacos e recongela devagar); lamaçal com bolhas
  estourando e brilho molhado. Bacia atrás dos personagens e
  véu translúcido na frente: quem entra na água fica com as
  pernas submersas de verdade.
- Física do terreno nos personagens (rig): tração, fator de
  velocidade, afundamento e submersão injetados a cada tick.
  No gelo acelera/freia deslizando e o knockback atravessa a
  placa; na lama a velocidade corta para ~0,38×, o corpo
  afunda e o pulo pesa; na água anda devagar submerso e a
  queda amortece com arrasto, empuxo e velocidade terminal de
  afundamento baixa. Borda da zona mistura o efeito suave.
- Física do terreno nos corpos rígidos: atrito com o chão
  multiplicado pela tração (caixa desliza no gelo, segura na
  lama) e empuxo ∝ fração submersa e material — bola e tábua
  boiam alto, caixa boia com a tampa fora, barril cheio mal
  boia; água acorda corpo dormindo no fundo.
- Roteiro: evento `environment` (`Water`/`Ice`/`Mud`/`Clear`,
  `x`/`width` 120–1600/`depth` 10–150 validados); golpe e
  explosão no terreno danificam a zona; seek desfaz tudo.
  Docs em docs/roteiro.md.
- Testes: 148 → 156 (efeito/borda, submersão e nível da água,
  gelo racha/quebra/recongela, substituição de zona, rig
  gelo/lama/água, empuxo boiando, atrito gelo×lama e
  integração no roteiro com seek e validação).

### Rodada 18 — Projéteis, ricochete e escudo que reflete (P6)

- Novo `crates/anime-fx/src/projectile.rs`: esfera de energia
  com trajetória curvada pela gravidade do lugar (rua curva,
  Lua 0,16 curva pouco, espaço vai reto), arrasto leve, rastro
  brilhante, ricochete no chão/paredes perdendo energia (até
  3; sem ricochete ou devagar demais, explode empurrando os
  objetos perto) e passo fixo de 240 Hz determinístico em
  qualquer fps.
- Escudo de energia: bolha com integridade visível nos
  segmentos do anel que REFLETE a esfera de volta para quem
  atirou (reflexão especular com leve ganho de velocidade,
  dono troca), gastando integridade ∝ força até quebrar com
  clarão; regenera devagar ligado e mais rápido desligado.
- Impactos de verdade: personagem apanha dano/empurrão ∝
  força (força 2 ≈ soco, força 3 ≈ 19 HP; `Dodge` deixa a
  esfera atravessar, KO não apanha, dono imune no tiro),
  objeto físico recebe impulso no corpo rígido (caixa
  voa/gira, barril pode detonar em cadeia).
- Roteiro: evento `projectile` (`Fire`/`Volley` em leque com
  `count` 1–12/`Shield`/`DropShield`, `vx`/`vy`/`force`
  validados); ações novas `Blast` (carrega e dispara com as
  duas mãos) e `Shield` (braços cruzados segurando a bolha)
  no rig, parser de presets e GUI; seek desfaz tudo.
  Docs em docs/roteiro.md.
- Testes: 139 → 148 (trajetória/reta no espaço, ricochete e
  explosão, reflexão gastando escudo, quebra após tiros
  fortes, acerto/dono imune/esquiva, objeto físico e leque,
  determinismo entre fps, pose Blast/Shield, integração no
  roteiro com reflexão acertando quem atirou e validação).

### Rodada 17 — Escalar parede, ragdoll e vento no corpo (P2/P7)

- Escalar (P2): ação nova `Climb` — sobe/desce parede ou
  fachada com mãos e pés alternados agarrando a superfície
  (fase pela distância escalada: parado na parede, pose
  congelada segurando), gravidade suspensa, inércia leve na
  troca de sentido, topo de parede que não deixa sair do
  mundo, descer até o chão pousa de pé e trocar de ação no
  alto solta a parede e cai. Roteiro: campo novo `move_vy`
  (−600..600, validado com erro nomeado; negativo sobe,
  positivo desce, 0 segura). GUI e parser de presets com a
  ação; seek para trás desfaz a escalada.
- Ragdoll (P2): golpe que lança gira o corpo inteiro no ar
  com inércia angular (impulso maior gira mais rápido, KO
  lançado gira ~1,5× — corpo mole), membros soltos
  balançando pela rotação; ao pousar o ângulo assenta de
  volta (KO cai na pose caída com estrelas).
- Vento no corpo (P2/P7): rajada forte do cenário arrasta
  quem está parado no chão (velocidade de arrasto limitada
  pelo atrito) e acelera quem foi lançado (HitReact/KO),
  inclinando o tronco a favor do vento; vento fraco não
  mexe e quem corre/pula comanda o próprio corpo (vento só
  na capa/cabelo, como antes).
- Testes: 135 → 139 (escalar sobe/segura/desce/pousa/solta e
  cai, ragdoll gira no ar e assenta com KO girando mais,
  vento forte arrasta/inclina sem mexer no fraco nem em quem
  corre, integração no roteiro com `move_vy`/seek/validação).

### Rodada 16 — Agarrar, carregar e arremessar objetos (P2)

- Física dos personagens (P2): o ator agarra objeto físico
  próximo (caixa/bola/barril/tábua), carrega nas mãos — o
  corpo acompanha a âncora à frente do peito subindo com
  inércia (pesado demora mais a levantar), sem cair, colidir
  ou ser arrancado por golpe/explosão —, arremessa com
  velocidade ∝ força/massa e giro (mesma força: bola voa
  longe, barril mal sai da mão) e solta, caindo com a
  gravidade. Apanhar ou cair em KO abre a mão e larga o
  objeto. Empurrão/momento dos golpes e da corrida (rodadas
  05/15) mantidos e cobertos pelos testes existentes.
- Peso de verdade em quem carrega: velocidade de Walk/Run
  freada pela massa (bola 0,85×, caixa 0,67×, barril 0,56×),
  tronco inclinado e quadril abaixado proporcionais à carga,
  mãos nos cantos de baixo do objeto e pulo mais curto.
- Roteiro: eventos `physics` novos `Grab` (objeto mais perto
  da frente do ator ou do ponto `x`/`y`; longe não agarra),
  `Throw` (`force` 0–12, direção `vx`/`vy` opcional) e
  `Drop`, validados com erro nomeado; ações novas `Grab`,
  `Carry` e `Throw` no rig, no parser de presets e na GUI.
  Seek para trás desfaz o agarrão. Docs em docs/roteiro.md.
- Testes: 128 → 135 (agarrar só perto/carregar acompanha sem
  cair, arremesso leve voa mais que pesado na simulação,
  soltar cai e quica, pose pesada/mãos no objeto/pulo curto,
  Grab abaixa e Throw arma e lança, integração no roteiro
  com freio do peso/arremesso/seek/validação e Drop/KO
  largando o objeto).

### Rodada 15 — Núcleo de corpos rígidos: massa, impulso e pilha (P1/P5)

- Novo módulo `crates/anime-fx/src/physics.rs`: corpos rígidos 2D
  de verdade — massa, momento linear/angular, inércia (caixa e
  disco), impulso com restituição, atrito estático/dinâmico de
  Coulomb, torque pelo ponto de contato (empurrar no topo gira,
  no centro só translada), colisão caixa×caixa (SAT), bola×caixa
  e bola×bola, chão/paredes, dormência (sleep) de pilha assentada
  e passo fixo de 240 Hz com acumulador: 24, 30 ou 60 fps de
  render produzem a mesma trajetória, determinística.
- Objetos da rua com massa própria (P5): caixa de madeira
  empilhável em pirâmide que racha conforme o dano e quebra em
  3 tábuas físicas, barril pesado (vermelho = tanque explosivo,
  detona e gera onda secundária em cadeia), bola que quica
  perdendo altura e rola com as faixas girando, tábua. Sombra
  projetada encolhe com a altura; desenho cel-shading com
  rachaduras por integridade.
- Integração total: soco/chute lançam os objetos girando,
  explosão (`destruction`) joga conforme a massa (o leve voa
  mais que o pesado com a mesma onda), ator correndo empurra o
  que está no caminho (bola sai, barril mal se mexe) e a
  gravidade segue o lugar (rua 1, Lua 0,16, espaço ~0).
- Roteiro: evento `physics` novo (`SpawnCrate`, `SpawnBarrel`,
  `SpawnBall`, `SpawnPlank`, `SpawnStack` com `count` 1–6,
  `Impulse` radial, `Clear`; `x`/`y`/`vx`/`vy`/`radius`/`force`
  validados com erro nomeado). Seek para trás reconstrói.
  Docs em docs/roteiro.md.
- Testes: 119 → 128 (momento conservado na colisão elástica,
  pilha empilha e dorme, atrito para a caixa e a bola rola mais,
  quique perdendo altura, mesmo impulso move leve mais que
  pesado e gira no topo, explosão derruba pilha/quebra caixa/
  barril explode, passo fixo independente do fps e
  determinístico, soco acorda e lança, e integração no roteiro
  com pilha/soco/explosão/seek/validação).

### Rodada 14 — Dano/integridade: HP, KO e recuperação (item 12)

- Personagem com vida de verdade (100 HP): soco tira 12, chute
  22, explosão fere com falloff radial por força/distância e
  queda brutal (acima de 950 px/s) machuca proporcional. Os
  campos antes mortos ganharam função: `damage` normalizado,
  hematomas/arranhões por força do golpe e membros que ficam
  machucados conforme a vida cai (e voltam ao curar).
- Reação proporcional: empurrão, squash e recuo do `HitReact`
  escalam com o dano; `Dodge` no instante do impacto esquiva
  sem apanhar; barra de HP acima da cabeça (verde/amarela/
  vermelha piscando) e hematoma roxo na bochecha.
- KO de verdade: HP zerado derruba caído de costas com estrelas
  girando, estado travado (roteiro não levanta, golpe não bate
  em caído, cura comum não acorda), acorda sozinho em ~4,5 s
  com 30% de HP agachado. Regeneração fora de combate (3 s sem
  apanhar; `PowerUp` cura rápido, `Idle`/`Sit` devagar).
- Roteiro: evento `health` novo (`Damage`/`Heal`/`Revive` com
  `amount` em HP, validado), ação `KnockedOut` na GUI e no
  parser de presets (que também ganhou `Build`/`Drive`, que
  faltavam). Seek para trás desfaz dano e KO.
- Testes: 113 → 119 (dano proporcional/hematoma/membro, KO
  travado e acordando, regeneração/PowerUp, soco/esquiva/KO/
  revive no roteiro, explosão perto x longe, barra de HP em
  pixels).

### Rodada 13 — Áudio completo: estéreo, ducking, pitch e 8 visemas (item 11)

- Trilha ESTÉREO de verdade: voz e SFX com pan de potência igual
  pela posição do ator na tela (integrando `move_vx`, voz limitada
  a ±0,65 e SFX a ±0,8 para nunca sumir de um ouvido); WAV/MP4
  saem com 2 canais.
- DUCKING do BGM: a música abaixa para 35% durante cada fala
  (margem de 0,15 s, ataque 0,08 s, release 0,35 s) e volta suave
  depois; masterização final normaliza o pico para 0,89 (só
  atenua) com fade de 10 ms nas pontas.
- Pitch SEM mudar a duração: reamostragem + time-stretch WSOLA
  (janela de Hann com busca de correlação) de volta ao tamanho
  original — legenda e lip-sync não dessincronizam mais quando o
  `pitch_ratio` do personagem difere de 1.
- Lip-sync com os 8 visemas: RMS + cruzamento de zero +
  frequência dominante estimada classificam Closed/A/E/I/O/U/FV,
  mediana de 3 contra cintilação e vale curto entre vogais vira
  MBP (fechamento bilabial). Cada visema ganhou boca própria no
  desenho (A com língua, U biquinho, I largo com dentes, FV
  dentes no lábio, MBP lábios prensados).

### Rodada 12 — Foguete espacial físico e destrutível (E5)

- Novo módulo `crates/anime-fx/src/rocket.rs`: foguete com
  propulsão de verdade (acelerador 0..=1, ~1,8× a gravidade da
  rua), chama tremulante e exaustão de fogo+fumaça do bocal,
  piloto e passageiro visíveis nas janelas redondas da cápsula,
  escotilha que abre, casco cel-shading com aletas/faixas/rebites.
- Voo sincronizado com o cosmos: a ignição na rua sobe a
  altitude sem corte (cidade afunda, ar rareia, gravidade cai),
  manobra de impulso com rotação e inércia conservada no espaço,
  e pouso GUIADO por controlador PD (inclina para frear na
  horizontal, modula o acelerador na vertical) na Lua ou de
  volta na plataforma da rua. Toque forte amassa/racha o vidro,
  queda brutal quebra.
- Lua como superfície de pouso (`moon_approach` no cosmos): ela
  se aproxima, o centro desce para baixo do quadro e a
  superfície vira um arco onde o foguete pousa e os atores
  pisam com gravidade lunar 0,16; ao decolar, ela recua.
- DESTRUTÍVEL como tudo no motor: `destruction` e soco/chute
  amassam, racham o vidro e empurram/giram; integridade zerada
  (explosão força ~3 em cima — tanques de combustível) quebra
  o foguete em 15 pedaços físicos nomeados (nariz, cápsulas,
  tanque, aletas, motor) com massa, rotação, quique, atrito e
  dormência; ocupantes ejetados; motor danificado perde força
  e solta fumaça.
- Roteiro: evento `rocket` novo (`SpawnRocket`, `EnterRocket`,
  `Ignite`, `Thrust`, `Maneuver`, `LandMoon`, `LandEarth`,
  `ExitRocket`) validado (acelerador 0–1, inclinação -1,2–1,2,
  força 0–12); seek para trás reconstrói. Docs em
  docs/roteiro.md.
- Testes: 100 → 108 (ignição vence a gravidade, inércia no
  espaço, pouso guiado Terra/Lua, explosão em pedaços que caem
  e dormem, soco/queda brutal/determinismo, Lua-superfície,
  frame do foguete em pixels e viagem completa rua→espaço→
  Lua→Terra com seek no render).

### Rodada 11 — Cenário detalhado (V3/C5/C8) e Sol reacendido

- SALTO VISUAL do cenário: prédios com paleta de fachada variada
  (tijolo, areia, ardósia, verde-azulado, ameixa, grafite), face
  lateral escura dando volume, lajes/pilastras/granulação,
  janelas com caixilho, cruzeta, cortina, reflexo, ar-condicionado
  e vidro quebrado com cacos, sacadas com grade, térreo comercial
  com vitrine acesa, toldo listrado, letreiro de neon piscando e
  porta, telhado com platibanda, caixa d'água e bloco de ar.
- Rua de verdade (C5): calçada com juntas de placa e manchas,
  meio-fio amarelo gasto, asfalto granulado, faixa central
  tracejada gasta, faixa de pedestre, bueiro, grelha de esgoto e
  poças refletindo o céu com brilho tremulando — tudo em
  coordenada do mundo, andando com a câmera sem nadar.
- Primeiro plano (C8): postes com fios em catenária e folhas no
  topo balançando, parallax rápido (1,55) na frente da câmera.
- REACENDER o Sol (`ReigniteSun` no evento `cosmos`): o plasma é
  freado e puxado de volta ao núcleo, a integridade sobe com o
  tempo, a supernova se desfaz e a luz retorna como amanhecer —
  o conserto do céu prometido na rodada 10. Golpe novo cancela a
  cura; Sol inteiro não reacende (sem evento fantasma).
- Bug corrigido na leitura visual: durante a descida apareciam
  DOIS sóis e DUAS luas (céu da rua + cosmos). Agora o Sol/Lua
  cósmicos nascem nas posições do céu da rua e migram ao subir,
  e o céu para de desenhá-los quando o cosmos assume.
- Testes: 97 → 100 (reacensão devolve a luz e puxa o plasma,
  cenário V3 em pixels — calçada/meio-fio/asfalto/vitrine/folhas
  e paleta variada — e evento no render com seek e amanhecer).

### Rodada 10 — Sol destrutível e supernova (E3)

- Sol DESTRUTÍVEL no mundo cósmico (`cosmos.rs`): integridade
  própria, mais duro que a Lua (0,30 de dano por força contra
  0,42; força ~3,4 explode), coroa com labaredas animadas que
  ficam violentas conforme racha, granulação, fissuras escuras
  pelo dano, núcleo encolhendo e fragmentos de plasma com massa,
  vida e temperatura (esfriam e dissipam).
- SUPERNOVA: flash de luz (>1) que desaba para ~0,10, onda de
  choque expandindo que empurra escombros da Lua, asteroides,
  plasma e atores ao cruzar cada corpo (força cai com a
  distância), anéis desenhados, resto apagado e ESCURECIMENTO
  PERMANENTE: a luz da cena cai com o dano, o sol do céu da rua
  apaga junto e voltar à Terra depois é voltar para a noite.
- Roteiro: eventos `cosmos` novos `DestroySun` e `Supernova`
  (garantida), validados como os demais; seek para trás
  reconstrói o Sol inteiro. Docs em docs/roteiro.md.
- Testes: 93 → 97 (Sol mais duro que a Lua/supernova apaga a
  luz, onda de choque empurra e plasma dissipa, frame quente→
  apagado em pixels, evento no render com seek e noite na volta).

### Rodada 09 — Carro dirigível com física completa (P3)

- Novo módulo `crates/anime-fx/src/vehicle.rs`: carro com motor de
  curva de torque, freio forte com derrapagem e marcas de pneu no
  asfalto, arrasto e atrito de rolamento, rodas girando pela
  distância, suspensão com molas sobre o relevo da rua e arfagem
  (acelera levanta o nariz, freia mergulha), ré virando a frente,
  farol com cone de luz, luz de freio, buzina com anéis, porta que
  abre, motorista e passageiro sentados dentro visíveis pelo vidro
  translúcido, volante desenhado.
- Carro DESTRUTÍVEL como tudo no motor: explosão lança/capota,
  amassa a lataria, racha o vidro e o pouso forte danifica mais;
  soco/chute amassam e balançam a suspensão (massa grande anda
  pouco); motor danificado perde força e solta fumaça; bater na
  borda do quadro amassa.
- Nova ação `Drive` no rig (sentado ao volante, mãos girando, pés
  nos pedais) e evento de roteiro `vehicle`
  (`SpawnCar`/`EnterCar`/`Drive`/`Brake`/`Honk`/`ExitCar`,
  acelerador validado -1..=1); GUI lista a ação nova e seek para
  trás desfaz direção e dano. Docs em docs/roteiro.md.
- Testes: 85 → 93 (acelerar/frear sem inverter, ré, suspensão/
  arfagem, marcas de derrapagem, explosão com pouso, soco,
  determinismo/borda e evento no render com seek).

### Rodada 08 — Construção tijolo a tijolo + interior da casa

- Novo módulo `crates/anime-fx/src/construction.rs`: casa levantada
  etapa a etapa de verdade — fundação com vergalhões, parede
  tijolo a tijolo com argamassa, juntas desencontradas, sentido
  alternado por fileira e vãos de porta/janela, vigas das duas
  águas, telhas fileira a fileira do beiral à cumeeira, porta,
  vidros com reflexo, floreiras, pintura varrendo a fachada e
  chaminé com fumaça viva. Canteiro animado: betoneira girando
  (para com a obra), carrinho de mão com argamassa, pilha de
  tijolos que diminui conforme a parede sobe, sacos de cimento,
  tábuas e andaime que some no acabamento.
- Interior habitável: `EnterHouse` abre a porta e a fachada some
  em corte transversal com moldura de profundidade, revelando
  sala (sofá, TV ligada animada, abajur, quadro, tapete) e
  cozinha (geladeira, fogão com panela soltando vapor, mesa
  posta), lustre aceso tingindo o cômodo; `ExitHouse` fecha.
- Casa DESTRUTÍVEL como tudo no motor: explosão e soco/chute
  quebram tijolos/telhas por integridade própria, peças caem com
  gravidade/rotação/quique e repousam empilhadas.
- Nova ação `Build` no rig (ciclo de pedreiro: levanta o martelo,
  bate assentando, confere; tijolo na outra mão) desenhada com
  martelo e tijolo nas mãos; roteiro ganha evento `construction`
  (`BuildHouse`/`EnterHouse`/`ExitHouse`, validado), GUI lista a
  ação nova e seek para trás desfaz a obra.
- Testes: 79 → 85 (etapas/monotonia dos tijolos, betoneira,
  destruição da casa com peças repousando, entrar/sair,
  determinismo e evento no render com seek).

### Rodada 07 — Salto visual: rosto, cabelo, luz e pós-processo (V1/V2/V4)

- Personagem redesenhado para parecer outro nível em frame (cobrança
  visual do Jhonatan): rosto 3/4 com DOIS olhos anime (íris com
  gradiente, pupila, dois brilhos, pálpebra grossa), sobrancelha e
  boca por expressão da ação (determinado/feliz/dor/surpresa),
  bochecha, sombra cel no rosto e cabelo em camadas (fundo escuro,
  mechas pontudas, fios internos, faixa de brilho, costeletas).
- Membros com volume de verdade: polígonos afunilados (coxa/ombro
  largos, pulso/tornozelo estreitos) com faixa de sombra cel e rim
  light, tronco curvo com jaqueta aberta/camisa/lapelas/dobras,
  mãos (punho com nós dos dedos; aberta com dedos no Wave) e botas
  com cano/biqueira/sola/brilho.
- Pós-processo cinematográfico em todo frame: vinheta suave, grão
  de filme determinístico por quadro e grading quente com
  saturação — aplicado depois do zoom e antes da legenda.
- Testes: 76 → 79 (expressão por ação, membro afunilado, vinheta/
  grão determinístico e íris nos dois olhos + rosto mudando por
  expressão, conferidos em pixels).

### Rodada 06 — Escala cósmica: espaço e Lua destrutível (E1/E2/E4)

- Novo mundo cósmico (`crates/anime-fx/src/cosmos.rs`): altitude
  normalizada rua → nuvens → estratosfera → espaço sem corte —
  cidade/rua afundam para fora do quadro, céu escurece, estrelas
  aparecem, arco da Terra embaixo, ar rareia (vento/chuva/capa
  perdem força) e a gravidade cai de 1 para ~0,04 com curva suave.
  Atores flutuam com limites suaves do quadro; `gravity_scale` no
  rig faz o mesmo pulo subir muito mais em gravidade baixa.
- Lua DESTRUTÍVEL: aproxima e cresce com a altitude, crateras,
  rachaduras proporcionais ao dano com brilho nas fendas, fragmentos
  com massa/rotação em órbita fraca ao redor (maré de escombros) e
  quebra total zerando a integridade. Chuva de meteoros com
  asteroides físicos e rastro de fogo.
- Roteiro: evento `cosmos` (`LaunchToSpace`/`DestroyMoon`/
  `MeteorShower`/`ReturnToEarth` com `force` validada); seek para
  trás reconstrói altitude e Lua. Sol destrutível (E3) e veículos
  espaciais (E5) seguem na fila.
- Testes: 69 → 76 (inclui regressão do chão afundando para fora do quadro sem panic).

### Rodada 05 — Partículas por tipo e céu em camadas destrutível (item 9 + C1/C2)

- Partículas tipadas (`ParticleKind`): poeira que cresce e assenta,
  faísca direcional com gravidade que quica no chão, fumaça que
  sobe expandindo, vapor, brasa de aura em espiral, fogo com núcleo
  claro e anel de onda — cada tipo com gravidade/arrasto/crescimento
  próprios, arrasto exponencial independente do fps, vento do
  cenário carregando poeira/fumaça/vapor e teto de 900 com
  reciclagem. Explosão completa (anel+fogo+faíscas+fumaça) na
  destruição, poeira de corrida atrás dos pés, poeira de pouso
  proporcional à queda, brasas contínuas de quem carrega aura,
  aura com camada externa defasada + núcleo e smear com fantasmas
  decrescentes.
- Céu vivo em camadas (`crates/anime-fx/src/sky.rs`): sol com coroa
  animada, lua crescente e 7 nuvens em 3 subcamadas com parallax
  próprio, empurradas pelo vento, com sombra projetada no chão.
  Nuvens DESTRUTÍVEIS: integridade visível (tufos somem ao rasgar),
  dissipação em vapor abrindo o céu, nuvem de tempestade atingida
  solta raio e a chuva para proporcionalmente às tempestades vivas;
  nuvem se reforma devagar (~50 s) e seek para trás reconstrói o céu.
- Roteiro: evento `sky` (`DissipateCloud`/`Lightning` com
  `x`/`y`/`radius`/`force` validados; sem `x`/`y` mira a nuvem viva
  mais perto do ator); explosão alta também rasga nuvens.
- Testes: 63 → 69.

### Rodada 04 — Destruição total do cenário (item 10A)

- Novo mundo destrutível (`crates/anime-fx/src/destruction.rs`): prédios
  com integridade por andar que racham proporcionalmente ao dano,
  inclinam com dano assimétrico e desabam em cadeia quando o térreo
  cede ou os andares de cima perdem apoio (estresse estrutural
  contínuo, sem precisar de nova explosão). O skyline decorativo
  histórico virou cidade física determinística; seek para trás
  reconstrói tudo intacto.
- Escombros físicos: cada andar que desaba vira blocos com massa,
  gravidade, rotação, quique amortecido, atrito, empilhamento sobre
  a pilha e dormência (teto de 420 com reciclagem do parado mais
  antigo); onda de choque empurra os escombros existentes.
- Postes tombam até o chão, carros amassam/inclinam e soltam fumaça,
  explosão perto do chão abre cratera com rachaduras (crateras
  sobrepostas fundem) e pouso pesado escava cratera pequena.
- Roteiro: evento `destruction` (`Blast`/`Explosion`/`Collapse` com
  `x`/`y`/`radius`/`force`, validado com erro nomeado), soco/chute
  danificam o cenário, e presets `building_preset` (categoria
  `buildings`) e `destruction_preset` (categoria
  `destruction_physics`) mandam em escala/resistência/força/
  escombros/tremor. Tremor e poeira proporcionais ao estrago real.
- Testes: 53 → 63.

### Rodada 03 — Verlet com colisão/vento e câmera que persegue

- Cabelo/capa Verlet: colisão com o corpo (cabeça+tronco) e com o
  chão (com atrito), subpassos e amortecimento exponencial no tempo
  (30 Hz e 240 Hz chegam ao mesmo lugar); vento do cenário vindo do
  preset de clima (Tempestade/Chuva/Neve/Brasas ou `wind_x`
  explícito) com rajadas determinísticas, somado ao vento aparente
  do movimento; a chuva inclina conforme o vento. A mecha de cabelo
  simulada agora é desenhada (antes era calculada e descartada).
- Câmera com comportamento real: Wide enquadra o grupo com pan suave
  + lookahead (o parallax finalmente anda — `cam.pos` nunca era
  movido), CloseUp/ImpactZoom perseguem o ator com antecipação pela
  velocidade e foco entre cabeça e pés (zoom não corta mais a cabeça
  no pulo); no impacto o zoom passa a perseguir quem apanhou. Molas
  criticamente amortecidas independentes do fps no lugar do lerp por
  frame; shake como trauma com amplitude proporcional a shake² e
  decaimento por segundo.
- Limpeza: removido `package.homepage` redundante das 7 crates
  (build sem warnings de manifest) e falas dos roteiros da raiz
  acentuadas em pt-BR ("Não me subestime!", "Que energia incrível!").
- Testes: 47 → 53.

### Rodada 02 — Passada, física e gravidade assimétrica

- Ciclo de caminhada/corrida amarrado à velocidade real: a fase da
  passada avança pela distância percorrida (pé plantado não patina,
  parado em Walk congela o ciclo, andar de costas roda ao contrário);
  amplitude da passada, altura do pé, balanço de braços oposto às
  pernas, inclinação do tronco e bob do quadril crescem com a
  velocidade.
- Física: atrito do chão e arrasto do ar como decaimento exponencial
  com deslocamento exato (resultado igual a 30 Hz e 240 Hz), atrito
  estático parando o deslize de vez, knockback decaindo pelo atrito;
  colisão ator×ator com troca de momento e restituição 0,35 só ao se
  aproximar, sem colisão ao pular por cima do outro; parede com
  quique amortecido e volta a Idle ao perder o embalo contra ela.
- Gravidade assimétrica: subida leve (0,85×), suspensão no ápice
  (0,60×) e descida decidida (1,45×), mesma altura de pulo com ritmo
  de anime; velocidade terminal de 1450 px/s e squash de pouso
  proporcional à queda sem saturar cedo.
- Correção achada no caminho: o atrito do chão comia o `move_vx`
  durante a antecipação do pulo.
- Testes: 40 → 47.

### Rodada 01 — Blend de pose, antecipação e follow-through

- Baseline: os 6 roteiros da raiz renderizam com `--no-tts`
  (1280×720@24, AAC 44,1 kHz, durações exatas, sem avisos).
- Transição entre ações com blend suave de pose (smoothstep; golpes
  0,09 s, posturas 0,18 s), pose anterior reancorada na posição atual;
  sinais de evento (impacto/smear) não são atrasados pelo blend e a
  escala de squash segue só a mola.
- Soco, chute e esquiva com fases interpoladas (antecipação → golpe
  eased → recuperação): nenhum alvo de mão/pé salta entre fases.
- Pulo com antecipação de 0,10 s (agacha e joga os braços para trás
  antes de sair do chão) e squash de pouso proporcional à velocidade
  da queda, com overshoot da mola.
- Testes: 36 → 40.

## Não lançado — 2026-12-21

Trabalho sobre o commit inicial, em quatro fases. Nada disso foi
publicado como release ainda.

### Fase 1 — Legenda e bugs

- Legenda com texto de verdade: fonte bitmap própria 5×7 com acentos
  pt-BR, quebra de linha, sincronizada à fala (duração real da voz
  quando há áudio).
- Smear do chute sobre o pé, sem dupla soma de coordenada.
- Impacto de golpe como evento único por disparo, com qualquer `dt`.
- Aura carregando por segundo, com decaimento fora do `PowerUp`.
- Ações temporais voltam sozinhas para `Idle`; redisparar a mesma
  ação funciona.
- CLI `render` ganhou `--no-tts` funcional.
- Erros de WAV/TTS viram aviso nomeado; diagnóstico do FFmpeg é
  capturado; voz em outra taxa é reamostrada para 44.100 Hz.
- Validação do roteiro antes de renderizar, com erros em português.

### Fase 2 — Catálogos ligados ao motor

- Contagem real: cada arquivo `*_100k.json` tem 125.000 registros;
  49 categorias oficiais e 5.935.001 presets oficiais, com manifest
  gerado em `catalogs/manifest.json`.
- Nova crate `anime-catalog`: loader preguiçoso por categoria, só o
  preset pedido é parseado, normalizadores dos esquemas legado e
  oficial.
- CLI `catalog index|list|get`.
- Roteiro aceita `character_preset`, `voice_preset`,
  `animation_preset` e `scenario_preset`, retrocompatível; trava de
  voz 1:1 ligada ao render; cenário aplicado no renderizador.
- Busca de preset na GUI.

### Fase 3 — Vozes e GUI de estúdio

- Voz única por personagem validada (`allow_voice_reuse` libera).
- TTS plugável por `tts_command`/`ANIME_TTS_COMMAND`, SAPI do Windows
  com voz por gênero/rate do preset e Piper documentado como backend
  local recomendado, provado no motor com vozes pt-BR distintas.
- `EpisodeSimulation` reutilizável compartilhada entre render e
  preview, com seek determinístico.
- GUI edita episódio real: abrir/salvar/salvar como, editor de
  atores e eventos, aplicar preset, preview da timeline com seek,
  render assíncrono com progresso e cancelar.
- BGM, chuva e volumes controláveis pelo roteiro.
- `sprite_rig` corrigido: todas as poses contam, `boot.png` sozinho
  não esconde o personagem, PNG inválido gera diagnóstico.

### Fase 4 — Higiene

- `LICENSE` MIT, metadados de pacote nas 7 crates, CI no GitHub
  Actions (testes + build release), documentação em `docs/`,
  `CONTRIBUTING.md`, este changelog, `.gitattributes`,
  `.editorconfig` e testes de CLI/partículas que faltavam.

## Base

- Commit inicial `067a12d`: motor de anime 2D local em Rust com
  6 crates, catálogos de presets, vozes de exemplo e episódios demo.
