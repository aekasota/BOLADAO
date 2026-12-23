<div align="center">

<img src="src-tauri/icons/128x128@2x.png" width="96" height="96" alt="Ícone do Boladão: disco com faixas Op-Art vermelhas e pretas" />

# BOLADÃO

**Cole um link, escolha o formato e fique com o vídeo ou o áudio. No Windows, no Linux e no macOS.**

Mais de mil sites, fila persistente, Oficina FFmpeg, downloads e troca de arquivos pelo celular, Modo Jogo e um fundo Op-Art em WebGL2 que reage ao cursor e à velocidade da rede. yt-dlp, Deno e FFmpeg já vêm dentro do app.

<p>
  <a href="https://github.com/aekasota/BOLADAO/releases/latest/download/Boladao-Instalador.exe"><img src="https://img.shields.io/badge/Baixar-Windows-FA023E?style=for-the-badge&labelColor=161616" alt="Baixar para Windows" /></a>
  <a href="#linux"><img src="https://img.shields.io/badge/Baixar-Linux-FA023E?style=for-the-badge&labelColor=161616" alt="Baixar para Linux: escolha o pacote da sua distribuição" /></a>
  <a href="https://github.com/aekasota/BOLADAO/releases/latest/download/Boladao-macos.dmg"><img src="https://img.shields.io/badge/Baixar-macOS-FA023E?style=for-the-badge&labelColor=161616" alt="Baixar para macOS" /></a>
</p>

<p>
  <img src="https://img.shields.io/badge/Tauri%202-Rust-1F1F23?style=for-the-badge&logo=tauri&logoColor=FA023E&labelColor=161616" alt="Tauri 2 e Rust" />
  <img src="https://img.shields.io/badge/React%2019-TypeScript-1F1F23?style=for-the-badge&logo=react&logoColor=FA023E&labelColor=161616" alt="React 19 e TypeScript" />
  <img src="https://img.shields.io/badge/WebGL2-Op--Art-1F1F23?style=for-the-badge&logo=webgl&logoColor=FA023E&labelColor=161616" alt="Fundo Op-Art em WebGL2" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/Licen%C3%A7a-MIT-1F1F23?style=for-the-badge&labelColor=161616" alt="Licença MIT" /></a>
  <a href="https://github.com/aekasota/BOLADAO/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/aekasota/BOLADAO/ci.yml?branch=main&style=for-the-badge&label=CI&labelColor=161616" alt="Estado do CI" /></a>
</p>

<p>
  <a href="#como-instalar"><strong>Instalar</strong></a>
  &nbsp;·&nbsp;
  <a href="#design">Design</a>
  &nbsp;·&nbsp;
  <a href="#recursos">Recursos</a>
  &nbsp;·&nbsp;
  <a href="#como-funciona">Como funciona</a>
  &nbsp;·&nbsp;
  <a href="#rodar-localmente">Rodar localmente</a>
  &nbsp;·&nbsp;
  <a href="#arquitetura">Arquitetura</a>
</p>

<br />

<img src="docs/screenshots/baixar-preview.png" width="100%" alt="Aba Baixar com um vídeo do YouTube sondado: presets, perfis de vídeo, resoluções e um aviso de compatibilidade com três opções" />
<br />
<sub>Um vídeo do YouTube depois da sondagem: resoluções reais, tamanho estimado e, quando o 4K não existe em MP4, três saídas.</sub>

</div>

<br />

## Por que o Boladão

Baixar vídeo no computador costuma ter duas saídas ruins: um site cheio de anúncios e pop-ups ou uma tarde configurando Python, `PATH`, `ffmpeg` e flags do yt-dlp no terminal.

O Boladão junta yt-dlp, FFmpeg e Deno em um aplicativo nativo. Você instala, cola um link e escolhe o formato. Tudo roda no seu computador, sem conta, sem anúncio e sem telemetria.

- **Nada para configurar.** yt-dlp `2026.12.12`, Deno `2.9.8` e FFmpeg são extraídos na primeira abertura. O próprio app se atualiza sozinho (no Linux, o AppImage) e confere a assinatura de cada versão.
- **Também no celular.** Na mesma rede, aponte a câmera para um QR Code, baixe pelo celular e passe arquivos entre ele e o computador. Não precisa instalar nada.
- **Fila que não se perde.** Se a internet cair, o app fechar ou o computador desligar no meio, cada download continua de onde parou.
- **Oficina FFmpeg.** Corta, junta, converte, gera GIF e comprime vídeo para caber no Discord ou no WhatsApp. Serve para o que você baixou e para o que já estava no computador.
- **Não atrapalha o jogo.** O limite de banda vale para a soma dos downloads, e o Modo Jogo entra sozinho quando você abre um jogo.
- **Biblioteca que examina o arquivo.** Loudness, forma de onda e um espectrograma que acusa quando a fonte já tinha perdas.
- **Transparente.** Avisa sobre DRM antes de tentar, explica cada erro com a ação para resolver e mostra o comando `yt-dlp` equivalente de cada download.

<br />

## Design

A identidade visual vem da Op-Art, a arte óptica dos anos 1960: duas cores chapadas, faixas de alto contraste e um fundo que parece se mover. O resto da interface fica quieto para não competir com ele. Os painéis são sólidos, com borda de 1 px e sem desfoque, transparência ou sombra.

<table>
  <tr>
    <td width="50%" align="center">
      <img src="docs/screenshots/tema-sangue.png" alt="Tema Sangue: faixas vermelhas e pretas" />
      <br />
      <strong>Sangue</strong> · padrão
    </td>
    <td width="50%" align="center">
      <img src="docs/screenshots/tema-papel.png" alt="Tema Papel: faixas pretas sobre creme" />
      <br />
      <strong>Papel</strong> · claro
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="docs/screenshots/tema-acido.png" alt="Tema Ácido: faixas verde-limão e pretas" />
      <br />
      <strong>Ácido</strong> · escuro
    </td>
    <td width="50%" align="center">
      <img src="docs/screenshots/tema-cobalto.png" alt="Tema Cobalto: faixas azul-cobalto e azul-noite" />
      <br />
      <strong>Cobalto</strong> · escuro
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="docs/screenshots/tema-breu.png" alt="Tema Breu: relevo grafite sobre preto absoluto, interface em creme" />
      <br />
      <strong>Breu</strong> · preto absoluto
    </td>
    <td width="50%" align="center">
      <img src="docs/screenshots/tema-nostalgia.jpg" alt="Tema Nostalgia: janela azul de 2001 sobre uma colina verde, com menu Iniciar no rodapé" />
      <br />
      <strong>Nostalgia</strong> · direto de 2001
    </td>
  </tr>
</table>

### Nostalgia

O sexto tema larga a Op-Art e volta para 2001: janelas azuis de cantos arredondados, botões com relevo, menu Iniciar no rodapé e uma colina verde de papel de parede. As telas, os atalhos e as funções ficam onde estavam.

<p align="center">
  <img src="docs/screenshots/nostalgia-player.jpg" width="100%" alt="Biblioteca no tema Nostalgia, com uma visualização de raios vermelhos desenhada a partir da música que está tocando" />
</p>

- **Visualizações ao vivo.** O player da Biblioteca desenha a música enquanto ela toca. As setas trocam o desenho, e o clique duplo abre em tela cheia. Só no Windows.
- **Do seu jeito.** Em *Ajustes → Aparência*, **Escolher foto** troca o papel de parede por uma imagem sua. Os sons do tema ficam na mesma tela e vêm desligados.
- **Feito aqui.** Os ícones são desenhados em SVG, os sons saem de fórmulas e a colina também. Com outro tema escolhido, nada disso é carregado.

### O fundo

Nos outros cinco temas, o fundo é um shader GLSL escrito à mão que roda em WebGL2. Ele gera um campo topográfico com ruído fBm distorcido (*domain warping*) e o corta em faixas na proporção 60/40, mais densas à direita da tela. As bordas são suavizadas com derivadas de tela (`fwidth`) e, onde as faixas ficariam finas demais, as cores se misturam para não formar moiré.

Ele também reage ao que acontece no app:

| Quando | O fundo |
|---|---|
| o cursor se move | deforma as faixas como uma lente; a força segue uma mola amortecida e cresce com a velocidade do mouse |
| você clica numa área vazia | solta uma onda radial a partir do clique |
| um download termina | solta uma onda a partir do item concluído na fila |
| você arrasta um link sobre a janela | puxa as faixas na direção do campo de link |
| a velocidade da rede sobe | faz as faixas correrem mais rápido, em escala logarítmica (`log1p` dos MB/s) |
| você troca de tema | migra as cores em 600 ms |

Tudo isso custa pouco:

- desenha um único triângulo de tela cheia, sem buffer de vértices, com densidade de pixels limitada a 1,5×;
- se a média de 60 quadros passa de 12 ms, a resolução interna cai para 85% e, se ainda for preciso, para 70%;
- depois de 30 s sem foco, roda a 15 fps; com a janela minimizada ou na bandeja, não desenha nada;
- com *Reduzir movimento*, com o Modo Jogo ativo ou com os efeitos de animação desligados no sistema, desenha um quadro estático e para (0% de GPU).

Em *Ajustes → Aparência* dá para trocar o tema e ajustar a intensidade do fundo (10% a 100%), a densidade das faixas (0,70× a 1,40×) e os quadros do fundo: na taxa do monitor (padrão), ou limitados a 60 ou 30 por segundo para gastar menos CPU e GPU.

### O logo é um furo

O retângulo ao lado do nome, no canto superior esquerdo, é um recorte de 24 × 16 px na pílula da marca. Por ele aparece o próprio shader, em contraste total, então o logo muda de cor com o tema e se mexe junto com o fundo. Repare nele nas capturas dos temas, logo acima.

### Notch, tipografia e movimento

- **Notch.** As abas ficam num notch que desce da borda superior da janela, com ombros côncavos de 14 px desenhados em SVG. A aba ativa é uma pílula que desliza entre as outras com uma mola (rigidez 420, amortecimento 34).
- **Janela própria.** Sem a moldura do sistema: o cabeçalho arrasta a janela, o clique duplo maximiza e os controles ficam em uma pílula à direita. No macOS, os botões nativos da janela ficam à esquerda, como em todo app do Mac, e a pílula da marca abre espaço para eles.
- **Tipografia.** Archivo variável (largura de 62% a 125%, peso de 100 a 900) no texto. Títulos e abas usam a largura máxima, peso 860 e caixa alta. Velocidades, tamanhos, tempos, caminhos e versões usam JetBrains Mono com algarismos tabulares, para que os números não tremam enquanto mudam. As duas fontes vão embutidas no app.
- **Progresso em listras.** As barras são listras diagonais nas cores do tema e correm mais rápido quanto maior a velocidade do download. Na pausa, elas param e ficam cinza; com erro, ficam âmbar; ao concluir, verdes. O carregamento e o seletor de temas usam as mesmas listras.
- **Barra de status.** Sempre visível: velocidade total com o gráfico dos últimos 60 s, itens ativos e na fila e, à direita, cinco botões: celulares, idioma, banda e disco, central de comandos e avisos. O de banda abre o limite ao vivo e mostra o espaço livre no disco de destino. Um ponto no ícone avisa que há um limite ligado, e o botão fica na cor do tema enquanto o Modo Jogo segura os downloads.
- **Movimento.** Durações de 120, 200 e 320 ms com a mesma curva de saída, e molas para o que muda de lugar. *Reduzir movimento* congela o fundo, as listras e as transições das abas.

### Texto

A interface nasceu em português do Brasil, com frases curtas e sem jargão, e fala também inglês e espanhol, os dois neutros, para soar natural em qualquer país. O idioma segue o do sistema e pode ser trocado na hora, no botão de idioma da barra de status. Números e datas acompanham a escolha, e o menu da bandeja e as notificações também.

Quando o yt-dlp falha, o app traduz o erro e oferece uma saída:

| O yt-dlp responde | O Boladão mostra | E oferece |
|---|---|---|
| `Sign in to confirm you're not a bot` | O YouTube pediu login para confirmar que você não é robô. | Conectar conta |
| `Requested format is not available` | Esse formato não existe para essa mídia. | Ajustar opções |
| `Unable to extract …` | O site mudou e o yt-dlp precisa de atualização. | Atualizar yt-dlp e tentar de novo |
| `HTTP Error 429` | Muitas requisições. O app vai esperar e tentar de novo. | Nova tentativa automática |

O app também avisa quando uma escolha não ajuda. Ao converter para WAV, a tela explica: *“Converter Opus/AAC para WAV/AIFF não melhora o som. Serve para abrir em editor ou DAW.”*

### Seis temas

Quatro temas escuros e dois claros. Cada um define o par de cores do fundo e o conjunto completo de tokens da interface (`--bg`, `--surface-1`, `--surface-2`, `--line`, `--text`, `--accent` e outros). A troca é instantânea, e nos cinco temas de Op-Art as cores do shader migram em 600 ms.

| Tema | Cores do fundo | Destaque da interface | Menor contraste |
|---|---|---|---|
| Sangue | `#FA023E` e `#161616` | `#FA023E` | 4,72:1 |
| Papel | `#161616` e `#F2EEE6` | `#C80032` | 4,80:1 |
| Ácido | `#C6FF00` e `#121212` | `#C6FF00` | 5,48:1 |
| Cobalto | `#2B4BFF` e `#0D0F1A` | `#5B78FF` | 5,15:1 |
| Breu | `#000000` e `#1A1A1A` | `#F2EEE6` | 5,75:1 |
| Nostalgia | papel de parede | `#316AC5` | 5,25:1 |

Um teste calcula a razão de contraste WCAG 2.1 de 16 combinações por tema (cinco cores de texto sobre três superfícies, mais o botão principal) e falha se alguma ficar abaixo de 4,5:1. É por isso que o Cobalto usa um azul mais claro nos botões: o `#2B4BFF` do fundo não passaria no teste.

<br />

## Recursos

### Colar e sondar

Cole o link em qualquer tela com <kbd>Ctrl</kbd> + <kbd>V</kbd> ou arraste-o para a janela. No Windows e no Linux, o app também oferece o link que você copiou, por 6 s, quando você volta para ele. O Boladão reconhece a plataforma na hora e faz uma única sondagem para mostrar título, capa, duração, resoluções reais e tamanho estimado.

- **Plataformas com tratamento próprio:** YouTube e YouTube Music, Instagram (Reels, posts e Stories), TikTok, X, Reddit, Twitch (VODs, clipes e lives), Vimeo, SoundCloud, Bandcamp, Facebook, Kick, Dailymotion e Bilibili. Os outros sites funcionam pelo caminho genérico, com os mais de 1.600 extratores do yt-dlp.
- **DRM avisado antes:** links do Spotify, Netflix, Disney+, Prime Video, Apple Music, Apple TV, Deezer e Tidal recebem um aviso direto, sem sondagem.
- **Vídeo dentro de playlist** (`watch?v=…&list=…`): o app pergunta se você quer só o vídeo (padrão) ou a playlist inteira.
- **Vários links de uma vez:** cole um trecho de conversa do WhatsApp ou do Discord e o app separa os links para baixar em lote.
- **Já baixado:** se o link já está na Biblioteca, o app avisa e pergunta se é para baixar de novo.

### Formatos, presets e extras

- **Áudio:** Original (sem reconversão), MP3 (V0 VBR ou 320 kbps CBR), M4A (AAC), Opus, FLAC, ALAC, WAV e AIFF. No WAV e no AIFF, você escolhe a profundidade (16 ou 24-bit, e 32-bit float no WAV) e a taxa (44,1, 48 ou 96 kHz).
- **Vídeo:** *Compatível* (MP4 H.264 + AAC), *Máxima qualidade* (MKV com AV1 ou VP9 e Opus, até 8K HDR, sem reconverter) ou *Personalizado* (MP4, MKV, WebM ou MOV, com o codec que você preferir).
- **Aviso de compatibilidade:** se você pede 4K em MP4 H.264 e essa resolução só existe em VP9 ou AV1, o app oferece três saídas: usar a maior resolução H.264, manter a original em MKV ou recodificar para H.264 (na GPU, quando houver).
- **Sete presets nativos:** *Original (áudio)*, *MP3 V0*, *WAV 24-bit / 48 kHz*, *Vídeo compatível 1080p*, *Vídeo máxima qualidade*, *Reels/TikTok (MP4)* e *Só o trecho*. Os seus entram com *Salvar atual*, e o app lembra a última escolha de cada plataforma.
- **Só o trecho:** marque um ou vários trechos e leve só eles, separados ou juntos em um arquivo. O *Corte preciso* não depende dos keyframes.
- **Legendas e capítulos:** legenda embutida ou em `.srt`, inclusive a automática; capítulos embutidos ou divididos em arquivos.
- **SponsorBlock:** remove ou marca patrocínios, aberturas e encerramentos. Em clipes, um atalho tira os trechos sem música.
- **Metadados:** capa quadrada 1:1, separação de "Artista - Título" e limpeza de sufixos como "(Official Video)".
- **Lives e estreias:** gravar a partir de agora, desde o início ou esperar a estreia começar. Quando o vídeo ainda não estreou, essa última opção já vem marcada.
- **Destino com prévia:** o caminho final aparece antes do download, montado a partir de modelos como `{artista}\{album}\{faixa}` e `{plataforma}\{canal}\{titulo} [{id}]`. São 12 campos, que também valem em inglês (`{artist}`, `{title}`…) e em espanhol (`{pista}`, `{año}`…).

### Playlists

<p align="center">
  <img src="docs/screenshots/baixar-playlist.png" width="100%" alt="Playlist do YouTube com 59 itens em MP3 V0: intervalo de 1 a 12 aplicado, filtros de Shorts e lives e numeração ligada" />
</p>

- Escolha os itens um a um, marque ou desmarque todos de uma vez ou aplique um intervalo (`Do #` / `Até #`).
- Ignore Shorts e lives, numere os arquivos (`01 - …`) ou junte tudo em um único arquivo.
- Os itens entram na fila como um grupo, com progresso próprio e botões para pausar e retomar o grupo inteiro.
- Em playlists com mais de 30 itens, o Boladão espaça as requisições para o site não bloquear por excesso de pedidos (HTTP 429).

### Oficina FFmpeg

A Oficina trabalha em dois momentos: logo depois de um download ou em arquivos que já estão no computador.

**No download.** Ligue as etapas na aba Baixar e elas rodam assim que o arquivo chega, na mesma barra de progresso.

<p align="center">
  <img src="docs/screenshots/baixar-oficina.png" width="100%" alt="Painel da Oficina FFmpeg na aba Baixar, com normalização de volume, velocidade, tom, tamanho máximo, GIF, legenda na imagem e transcrição" />
</p>

| Ferramenta | Opções | Como funciona |
|---|---|---|
| Normalizar volume | `−14`, `−16` ou `−23 LUFS` | `loudnorm` (EBU R128) em duas passadas: mede primeiro e aplica com `linear=true`, `TP=-1.0` e `LRA=11` |
| Cortar silêncio | início e fim, só em áudio | `silenceremove` com limiar de `-50 dB` nas duas pontas |
| Velocidade e tom | `0,75×` a `2×` · `−2` a `+2` semitons | cadeia de `atempo` · `rubberband` |
| Converter para edição | WAV, AIFF, FLAC e ALAC, pelo formato de áudio | reamostragem `soxr` (`precision=28`) e dither `triangular_hp` ao reduzir para 16-bit |
| Tamanho máximo | `10`, `16`, `25` ou `50 MB`, ou outro valor em MB ou GB | H.264 em duas passadas, mirando 94% do limite, com `+faststart`. Roda na CPU, porque o tamanho exato depende das duas passadas, e a tela avisa |
| GIF | 15 fps, 480 px de largura, até 60 s | `palettegen` + `paletteuse` com dither Bayer |
| Gravar legenda na imagem | legenda do próprio vídeo | filtro `subtitles` (libass) |
| Transcrever | `.srt` gerado no computador, só no Windows | filtro `whisper` do FFmpeg com o modelo `base` (experimental) |
| Recodificar | H.264, pelo aviso de compatibilidade | NVENC, Quick Sync, AMF ou VideoToolbox (Mac), validados por um encode real de 0,1 s. Sem GPU, `libx264`, com o motivo à vista; se a GPU falhar no meio, a Fila oferece **Tentar na CPU** |

**Em arquivos do computador.** <kbd>Ctrl</kbd> + <kbd>O</kbd>, arrastar arquivos para a janela ou **Abrir na Oficina**, na Biblioteca, abre o editor. O original nunca é alterado.

<p align="center">
  <img src="docs/screenshots/oficina-arquivos.png" width="100%" alt="Oficina com um vídeo do computador aberto: player, onda de áudio na linha do tempo, dois trechos com nome e as saídas MP4 e MP3" />
</p>

- **Trechos:** marque o início e o fim na linha do tempo com <kbd>I</kbd> e <kbd>O</kbd>, em até 64 trechos. Cada um vira um arquivo, ou todos se juntam em um só.
- **Formatos:** escolha vários de uma vez, como MP4, MP3 e GIF, cada um com o próprio nome e os próprios ajustes.
- **Som e imagem:** velocidade, tom, volume, entrada e saída gradual, estéreo ou mono, altura do vídeo e limite de tamanho, além de capa e metadados.
- **Sem surpresa:** *Conferir saídas* mostra os nomes e as pastas antes de começar, e <kbd>Ctrl</kbd> + <kbd>Z</kbd> desfaz cada edição.

### Fila

<p align="center">
  <img src="docs/screenshots/fila-ativa.png" width="100%" alt="Fila com downloads ativos, um grupo de playlist e itens esperando, cada um com a plataforma, o formato, a velocidade e o tempo que falta" />
</p>

A fila fica salva em SQLite. Pausar e retomar continua do ponto em que parou, e o que estava baixando quando o app fechou ou o computador desligou volta sozinho na próxima abertura.

- **Quantos por vez:** de 1 a 6 downloads simultâneos (3 por padrão), com limite por site: YouTube 2, Instagram 1, TikTok 1 e 2 para os demais. Tudo ajustável em *Ajustes → Rede e banda*.
- **Ordem:** arraste pela alça ⋮⋮ o que está esperando. No campo de link, <kbd>Ctrl</kbd> + <kbd>Enter</kbd> fura a fila (*Baixar agora*).
- **Erros temporários:** queda de rede, HTTP 429 e bloqueios passageiros geram novas tentativas automáticas, depois de 2 s, 8 s e 30 s.
- **Detalhes:** cada item mostra as últimas 300 linhas do log do yt-dlp e copia o comando equivalente, sem a credencial do proxy local.
- **Para outro programa:** arraste um item concluído pela alça ⋮⋮ direto para o Explorer, o Premiere, o DaVinci Resolve ou a sua DAW.
- **Fora de vista:** o ícone na barra de tarefas mostra o progresso médio, e a notificação só vem quando a fila esvazia. Fechar a janela com downloads em andamento leva o app para a bandeja, onde dá para pausar, retomar e trocar o limite de banda (no GNOME sem extensão de bandeja, a janela é minimizada).

### Acompanhamentos, agenda e ação ao concluir

<p align="center">
  <img src="docs/screenshots/acompanhamentos.png" width="100%" alt="Fila com Acompanhamentos aberto: uma playlist acompanhada, a última e a próxima consulta e três itens para revisar" />
</p>

- **Acompanhar:** em *Fila → Acompanhamentos*, cole o link de uma playlist ou de um canal. O app registra o que já existe, sem baixar o acervo, e depois confere a origem no intervalo em minutos ou nos dias da semana que você escolher.
- **Só as novidades:** elas esperam a sua revisão ou, se você preferir, entram sozinhas na fila. Dá para filtrar por termo, duração, Shorts, lives e estreias. O Boladão precisa estar aberto para conferir.
- **Agenda:** defina em que horários a fila pode começar e quanta banda ela usa em cada faixa, ou marque um download para uma hora certa.
- **Ao concluir:** quando a fila termina, o app pode suspender ou desligar o computador. Uma contagem de 60 s dá tempo de cancelar, na janela ou na bandeja. Com a janela oculta, ele espera a sua confirmação.

### Conectar celular

<p align="center">
  <img src="docs/screenshots/celular.png" width="100%" alt="Painel Celulares no computador, com um download pedido, mensagens e arquivos trocados, e a página do Boladão aberta no celular com um vídeo pronto para baixar" />
</p>

Com o celular na mesma rede do computador, você baixa por ele e passa arquivos de um para o outro, direto no navegador, sem instalar nada.

1. Clique no ícone de celular no rodapé, ou use <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>M</kbd>, e escolha **Abrir conexão**.
2. Aponte a câmera do celular para o QR Code. Se preferir, abra o endereço exibido e digite o código de seis números.
3. O celular entra no painel **Celulares**. A conversa dele reúne os downloads pedidos, os arquivos, os textos e os links trocados.

- **Baixar pelo celular:** cole o link no celular, escolha formato, preset e trechos e toque em **Baixar**. O pedido entra direto na fila do computador, sem ninguém para aprovar, e o arquivo chega no celular, no computador ou nos dois. O que a Biblioteca já tem é enviado na hora, sem baixar de novo.
- **Mandar para o celular:** em **Baixar**, escolha **Baixar em → Celular**. Também dá para enviar um item pronto da Fila ou da Biblioteca ou anexar arquivos na conversa. Eles ficam disponíveis no celular por 24 horas.
- **Receber do celular:** o pedido aparece na conversa com **Aceitar** e a pasta de destino. A pasta padrão fica em *Ajustes → Celular* (no Windows, `Downloads\Boladao - Recebidos`).
- **Até 4 celulares:** cada um vê só os próprios arquivos, pedidos e mensagens. O código muda a cada 2 minutos e vale para um aparelho só.
- **Rede de confiança:** a conexão usa HTTP sem criptografia e nunca sai da rede local, então não use em Wi-Fi público. O celular não recebe suas contas, seus cookies nem os caminhos do computador, e o histórico fica só no computador.

O [guia do celular](docs/CELULAR.md) traz os limites, a privacidade, o modo com aprovação e o que fazer quando o celular não conecta.

### Banda e Modo Jogo

Todo o tráfego dos downloads passa por um proxy local, em `127.0.0.1`, que aplica um *token bucket* compartilhado: o limite vale para a soma dos downloads, e não para cada um. HLS e DASH também respeitam o limite, porque o yt-dlp é obrigado a usar o downloader nativo.

- **Perfis:** *Sem limite*, *Equilibrado* (60% do maior pico medido na sua conexão nos últimos 7 dias), *Leve* (2 MB/s) ou *Personalizado*. A troca é feita na barra de status ou na bandeja e vale em menos de 1 s, mesmo no meio de um download.
- **Limite preciso:** cada socket recebe `SO_RCVBUF` de 256 KB antes de conectar, para o Windows não acumular megabytes em buffer, e as rajadas ficam limitadas a 125 ms de banda.
- **Plano B:** se o proxy não subir, o app usa `--limit-rate` e divide o limite entre os downloads.

<p align="center">
  <img src="docs/screenshots/ajustes-modo-jogo.png" width="100%" alt="Ajustes do Modo Jogo com controle automático, lista de executáveis e processos em execução para adicionar" />
</p>

O **Modo Jogo** entra sozinho quando encontra um jogo em tela cheia, com ou sem borda, ou um executável da sua lista. A lista já vem com CS2, Valorant, League of Legends, Dota 2 e Elden Ring, e os processos abertos aparecem como sugestão. Filme no navegador, apresentação e protetor de tela não contam como jogo. No Linux e no macOS, vale só a lista.

Enquanto ele está ativo, por padrão:

- a banda cai para o perfil Leve (2 MB/s) e só um download roda por vez;
- as conversões da Oficina rodam com a prioridade mais baixa do sistema;
- as notificações ficam em silêncio;
- o fundo congela em um quadro estático (0% de GPU).

Ele sai 10 s depois que o jogo fecha, para não oscilar em telas de carregamento, e pode ser forçado a ficar ligado ou desligado.

### Biblioteca

<p align="center">
  <img src="docs/screenshots/biblioteca.png" width="100%" alt="Biblioteca com músicas e vídeos, formas de onda e o detalhe de um MP3: player, ficha técnica, loudness e espectrograma" />
</p>

Todo download concluído entra na Biblioteca, com busca por título, canal, artista ou plataforma e filtro *Tudo*, *Áudio* ou *Vídeo*.

- **Ficha técnica:** contêiner, codecs, resolução, FPS, taxa de amostragem, taxa de bits, duração e capa, lidos pelo `ffprobe`. O loudness é medido em LUFS nos primeiros 180 s, e os áudios ganham forma de onda.
- **A fonte tinha perdas?** *Ver espectrograma de qualidade* desenha o espectrograma e compara a energia acima de 16,8 kHz com a faixa de 2 a 10 kHz. Quando os agudos somem num corte seco, o app avisa: *"Agudos cortam em ~16 kHz: a fonte tinha perdas."*
- **Metadados:** edite título, artista, álbum e capa de até 256 arquivos de uma vez, em cópias, sem recodificar.
- **Reaproveitar:** toque ali mesmo, arraste para outro programa, envie ao celular, abra na Oficina, baixe em outro formato ou acompanhe a playlist de origem.
- **Arquivos que mudaram de lugar:** **Localizar arquivo** ou **Localizar pasta movida** religa o item ao arquivo.
- **Sem susto:** **Remover da Biblioteca** mantém o arquivo no disco. **Apagar arquivo** é outra ação, com pergunta própria.

### Comandos, avisos e backup

<p align="center">
  <img src="docs/screenshots/comandos.png" width="100%" alt="Central de comandos aberta, com o campo Buscar comando e a lista de ações do app" />
</p>

- **Central de comandos:** <kbd>Ctrl</kbd> + <kbd>K</kbd> reúne as ações do app num campo de busca, dos downloads ao diagnóstico.
- **Avisos:** downloads concluídos, falhas, pedidos do celular e novidades dos acompanhamentos ficam no sino do rodapé.
- **Backup e favoritos:** leva seus presets, a aparência e o idioma para outro computador, sem contas nem caminhos. É ali também que você troca os [atalhos de teclado](#atalhos-de-teclado).

### Componentes e contas

<p align="center">
  <img src="docs/screenshots/ajustes-componentes.png" width="100%" alt="Componentes embutidos: versões de yt-dlp, Deno e FFmpeg, canais Stable e Nightly, codificadores de GPU validados e filtros detectados" />
</p>

- **Motores à vista:** versões instaladas, codificadores de GPU validados, filtros do FFmpeg detectados e busca entre os sites compatíveis.
- **Atualização do yt-dlp:** uma vez por semana o app consulta o GitHub em silêncio e avisa quando sai versão nova, no canal *Stable* ou *Nightly*. Ele baixa o pacote oficial, confere o hash em `SHA2-256SUMS` e guarda a versão anterior, para voltar com um clique.
- **Diagnóstico:** *Testar motores* mostra se yt-dlp, Deno e FFmpeg estão se entendendo. *Testar YouTube* confere um link público e diz o que falhou, e *Exportar relatório* salva tudo num arquivo.
- **Contas:** para conteúdo privado, restrito por idade ou Stories, o login acontece numa janela isolada, para Instagram, TikTok, X, Facebook, Twitch e Vimeo. No YouTube, prefira os cookies do Firefox ou importe um `cookies.txt`. Os cookies ficam protegidos pela DPAPI no Windows, pelo Keychain no macOS e pelo chaveiro do sistema no Linux.

<br />

## Como funciona

Do link colado ao arquivo na pasta:

1. **Classificação.** O link é analisado no próprio app: plataforma, tipo (vídeo, playlist, Reel, Story, live) e DRM, sem acessar a rede.
2. **Sondagem.** `yt-dlp -J --flat-playlist` traz metadados, formatos e itens de playlist. O resultado fica 10 minutos em cache, e a capa chega à interface pelo protocolo local `boladaomedia://`.
3. **Especificação.** As escolhas da tela viram um `DownloadSpec`. Uma função pura em Rust (`build_ytdlp_args`) transforma esse spec na lista de argumentos do yt-dlp, coberta por testes de snapshot.
4. **Fila.** O item é gravado no SQLite com prioridade, e o agendador respeita o limite global, o limite por site e o Modo Jogo.
5. **Download.** O yt-dlp roda sem shell, sem janela de console e dentro de um Job Object no Windows (num grupo de processos no Linux e no macOS), com o tráfego passando pelo proxy de banda. O progresso chega em linhas JSON marcadas (`BOLADAO_DL`, `BOLADAO_PP`, `BOLADAO_FILE`) e vira uma porcentagem que nunca volta para trás, mesmo quando vídeo e áudio chegam em streams separados.
6. **Oficina.** Se houver etapas configuradas, o FFmpeg processa o arquivo e informa o avanço por `-progress pipe:1`.
7. **Biblioteca.** O arquivo final passa por `ffprobe`, loudness e forma de onda e entra na Biblioteca, enquanto o fundo pulsa a partir do item concluído.

Se algo falhar, o erro do yt-dlp vira uma mensagem no idioma da interface com uma ação sugerida, e as falhas temporárias voltam para a fila sozinhas.

<br />

## Como instalar

| Sistema | Baixe | Funciona em |
|---|---|---|
| [Windows](#windows) | [`Boladao-Instalador.exe`](https://github.com/aekasota/BOLADAO/releases/latest/download/Boladao-Instalador.exe) | Windows 10 e 11, 64 bits |
| [Linux](#linux) | AppImage, `.deb` ou `.rpm`, conforme a distribuição | x86_64 e ARM64, com glibc 2.35 ou mais nova |
| [macOS](#macos) | [`Boladao-macos.dmg`](https://github.com/aekasota/BOLADAO/releases/latest/download/Boladao-macos.dmg) | macOS 12 ou mais novo, Apple Silicon e Intel |

Todas as versões, com as notas de cada uma, ficam na [página de releases](https://github.com/aekasota/BOLADAO/releases).

**Atualização automática.** No Windows, no macOS e no AppImage do Linux, o Boladão procura versão nova ao abrir e a cada 6 horas. Ele baixa o pacote em segundo plano, dentro do limite de banda, confere a assinatura digital e mostra um aviso discreto. A versão entra ao clicar em **Reiniciar agora** ou na próxima vez que o app abrir, e os downloads em andamento continuam de onde pararam.

### Windows

<p align="center">
  <img src="docs/screenshots/instalador-opart.png" width="640" alt="Instalador do Boladão com pasta de instalação, atalhos e versões dos motores" />
</p>

1. Baixe o [**`Boladao-Instalador.exe`**](https://github.com/aekasota/BOLADAO/releases/latest/download/Boladao-Instalador.exe) (cerca de 144 MB) e abra. Ele não pede permissão de administrador.
2. Confira a pasta (o padrão é `%LOCALAPPDATA%\Programs\Boladão`), escolha os atalhos e clique em **INSTALAR AGORA**.

O instalador é o próprio Boladão em outro modo. Ele copia o app, cria as pastas `Músicas\Boladão` e `Vídeos\Boladão`, extrai os motores e registra o app em *Aplicativos instalados*, com desinstalador próprio. Se o Microsoft Edge WebView2 não estiver presente, ele é instalado antes de tudo.

**Requisitos:** Windows 10 ou 11 de 64 bits e cerca de 530 MB livres (o app mais os motores extraídos).

> [!NOTE]
> **SmartScreen:** o executável não tem assinatura digital, então na primeira execução o Windows pode mostrar *"O Windows protegeu o computador"*. Clique em **Mais informações** e depois em **Executar assim mesmo**, ou compile a partir do código seguindo [Rodar localmente](#rodar-localmente).

**Para desinstalar,** abra *Configurações → Aplicativos*, encontre o Boladão e clique em **Desinstalar**. Suas músicas e vídeos nunca são apagados. Uma opção extra remove também configurações, fila e cookies salvos.

### Linux

Baixe o arquivo da sua distribuição:

| Distribuição | PC comum (x86_64) | ARM64 |
|---|---|---|
| Ubuntu, Debian, Mint, Pop!_OS | [`Boladao-linux-amd64.deb`](https://github.com/aekasota/BOLADAO/releases/latest/download/Boladao-linux-amd64.deb) | [`Boladao-linux-arm64.deb`](https://github.com/aekasota/BOLADAO/releases/latest/download/Boladao-linux-arm64.deb) |
| Fedora, openSUSE | [`Boladao-linux-x86_64.rpm`](https://github.com/aekasota/BOLADAO/releases/latest/download/Boladao-linux-x86_64.rpm) | [`Boladao-linux-aarch64.rpm`](https://github.com/aekasota/BOLADAO/releases/latest/download/Boladao-linux-aarch64.rpm) |
| Arch e outras | [`Boladao-linux-x86_64.AppImage`](https://github.com/aekasota/BOLADAO/releases/latest/download/Boladao-linux-x86_64.AppImage) | [`Boladao-linux-aarch64.AppImage`](https://github.com/aekasota/BOLADAO/releases/latest/download/Boladao-linux-aarch64.AppImage) |

Não sabe a arquitetura? Rode `uname -m`: `x86_64` é o PC comum, e `aarch64` é ARM64, como um Raspberry Pi com sistema de 64 bits.

Depois, abra o terminal na pasta do arquivo e rode as linhas da sua distribuição. Em ARM64, troque só o nome do arquivo.

```bash
# Ubuntu, Debian, Mint e Pop!_OS
sudo apt install ./Boladao-linux-amd64.deb

# Fedora
sudo dnf install ./Boladao-linux-x86_64.rpm

# openSUSE
sudo zypper install --allow-unsigned-rpm ./Boladao-linux-x86_64.rpm

# Arch e outras: o AppImage abre direto, sem instalar
chmod +x Boladao-linux-x86_64.AppImage
./Boladao-linux-x86_64.AppImage
```

- **Atualização.** O AppImage troca o próprio arquivo, então deixe-o numa pasta em que você possa gravar. O `.deb` e o `.rpm` não se atualizam: a cada versão, baixe o arquivo novo e rode o mesmo comando.
- **Se o AppImage disser *Cannot mount AppImage*,** instale o pacote `fuse3` da sua distribuição. O FUSE 2 (`libfuse2`), que muitos AppImages pedem, não é necessário aqui.
- **Para desinstalar,** use `sudo apt remove boladao`, `sudo dnf remove boladao` ou `sudo zypper remove boladao`. O AppImage é só apagar o arquivo. Seus downloads e ajustes ficam. Para apagar também os ajustes, a fila e os motores, remova `~/.config/boladao`, `~/.local/share/boladao` e `~/.local/share/br.boladao.desktop`.

**Requisitos:** glibc 2.35 ou mais nova, do Ubuntu 22.04 e do Debian 12 em diante. O `.deb` e o `.rpm` usam o WebKitGTK 4.1 da distribuição; o AppImage já traz o dele.

**Onde foi testado (x86_64).** Em cada uma destas, num sistema limpo, o pacote foi instalado, o app abriu, tocou um vídeo e foi desinstalado sem deixar arquivos: Debian 12 e 13, Ubuntu 22.04, 24.04 e 26.04, a base do Linux Mint 22, Fedora 44 e 45, openSUSE Tumbleweed e Leap 16.1 e Arch (AppImage). Os pacotes ARM64 passam pelo mesmo teste no GitHub Actions antes de cada release, mas ainda não foram testados num Raspberry Pi de verdade.

**Não funciona em:** sistemas de 32 bits (inclusive o Raspberry Pi OS de 32 bits), Ubuntu 20.04, Debian 11, RHEL, Alma e Rocky 9 (glibc mais antiga) e distribuições sem glibc, como o Alpine. No RHEL, Alma e Rocky 10, o `.rpm` não instala, porque falta o WebKitGTK 4.1. Não há pacote Flatpak, Snap nem AUR.

### macOS

1. Baixe o [**`Boladao-macos.dmg`**](https://github.com/aekasota/BOLADAO/releases/latest/download/Boladao-macos.dmg), que roda nativo em Macs com Apple Silicon e com Intel.
2. Abra o `.dmg` e arraste o Boladão para *Aplicativos*.

**Requisitos:** macOS 12 Monterey ou mais novo.

> [!NOTE]
> **Gatekeeper:** o app não é notarizado pela Apple, então o macOS recusa a primeira abertura. Abra *Ajustes do Sistema → Privacidade e Segurança* (no macOS 12, *Preferências do Sistema → Segurança e Privacidade*), procure o aviso sobre o Boladão e clique em **Abrir Mesmo Assim**. Isso só é preciso uma vez. As atualizações automáticas chegam sem esse aviso.

<br />

## Atalhos de teclado

| Atalho | Ação |
|---|---|
| <kbd>Ctrl</kbd> + <kbd>K</kbd> | Abre a central de comandos |
| <kbd>Ctrl</kbd> + <kbd>O</kbd> | Abre arquivos do computador na **Oficina** |
| <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>M</kbd> | Abre o painel **Celulares** |
| <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>V</kbd> | Baixa o link copiado direto, com o preset favorito (na primeira vez, pede para escolher um) |
| <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>A</kbd> · <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>V</kbd> | O mesmo, forçando áudio · vídeo |
| <kbd>Ctrl</kbd> + <kbd>L</kbd> | Vai para **Baixar** e foca o campo de link |
| <kbd>Ctrl</kbd> + <kbd>1</kbd> a <kbd>4</kbd> | Alterna entre **Baixar**, **Fila**, **Biblioteca** e **Ajustes** |
| <kbd>Ctrl</kbd> + <kbd>,</kbd> | Abre **Ajustes** |
| <kbd>Ctrl</kbd> + <kbd>V</kbd> | Fora de um campo de texto, cola o link em **Baixar** e começa a sondagem |
| <kbd>Enter</kbd> | No campo de link, adiciona à fila |
| <kbd>Ctrl</kbd> + <kbd>Enter</kbd> | No campo de link, **Baixar agora** (vai para o topo da fila) |
| <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>P</kbd> | Pausa todos os downloads |
| <kbd>Espaço</kbd> | Na **Fila**, pausa ou retoma o item selecionado |
| <kbd>Delete</kbd> | Na **Fila**, remove os itens selecionados |
| <kbd>Ctrl</kbd> + clique | Na **Fila**, seleciona vários itens |

No macOS, <kbd>Ctrl</kbd> vira <kbd>⌘</kbd>. Os atalhos de comandos, Oficina, celular e download rápido podem ser trocados em *Backup e favoritos*.

<br />

## Rodar localmente

### Pré-requisitos

| Ferramenta | Versão | Observação |
|---|---|---|
| Windows | 10 (versão 1803 ou mais nova) ou 11, x64 | `curl.exe` e PowerShell 5.1 já vêm com o sistema |
| Linux | Ubuntu 22.04 ou mais novo (ou equivalente), x86_64 ou ARM64 | `sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libdbus-1-dev`, mais Python 3 |
| macOS | 12 ou mais novo | Ferramentas de linha de comando do Xcode (`xcode-select --install`) e Python 3 |
| [Rust](https://rustup.rs/) | estável | no Windows, a toolchain `stable-x86_64-pc-windows-msvc` |
| [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) | carga de trabalho *Desenvolvimento para desktop com C++* | só no Windows: fornece o linker do MSVC |
| [Node.js](https://nodejs.org/) | 22 ou mais novo, com npm | é a versão usada no CI |
| [WebView2 Runtime](https://developer.microsoft.com/pt-br/microsoft-edge/webview2/) | Evergreen | só no Windows: já vem no Windows 11 e no Windows 10 atualizado |

Reserve espaço em disco: no Windows, os motores baixados ocupam cerca de 550 MB (167 MB em `vendor/cache` e 383 MB em `vendor/bin`), e a pasta `src-tauri/target` pode passar de 10 GB com builds de debug e release.

### 1. Clonar o repositório

```powershell
git clone https://github.com/aekasota/BOLADAO.git
cd BOLADAO
```

### 2. Baixar os motores

```powershell
# Windows
powershell -ExecutionPolicy Bypass -File scripts/fetch-binaries.ps1
```

```bash
# Linux e macOS
python3 scripts/fetch-binaries.py
```

O script lê o manifesto do seu sistema em [`vendor/`](vendor/), baixa yt-dlp, Deno e FFmpeg das origens fixadas nele, confere o SHA-256 de cada pacote e prepara tudo em `vendor/bin/`, pasta ignorada pelo Git.

- **Windows:** o hash de yt-dlp e Deno também precisa aparecer nos arquivos de checksum oficiais (`SHA2-256SUMS` e `.sha256sum`). O script baixa ainda o bootstrapper do WebView2, que vai embutido no instalador e só é aceito com assinatura Authenticode válida da Microsoft. Os pacotes ficam em cache em `vendor/cache/`; use `-Force` para baixar de novo.
- **Linux:** o FFmpeg vem dos builds do [BtbN](https://github.com/BtbN/FFmpeg-Builds), na mesma versão 9.0.2 do Windows, para x86_64 e ARM64.
- **macOS:** o FFmpeg é compilado a partir do código-fonte oficial ([`scripts/build-ffmpeg-macos.sh`](scripts/build-ffmpeg-macos.sh)), com x264, LAME, Opus e VideoToolbox. Leva alguns minutos na primeira vez.

> [!IMPORTANT]
> Rode este passo antes de qualquer `cargo` ou `npm run tauri`. O [`src-tauri/build.rs`](src-tauri/build.rs) empacota os motores do sistema dentro do binário e interrompe a compilação se eles não existirem.

### 3. Instalar as dependências do frontend

```powershell
npm install
```

### 4. Rodar em modo de desenvolvimento

```powershell
npm run tauri dev
```

O Tauri sobe o Vite em `http://localhost:1420` e abre o app com recarga a quente. A primeira compilação demora alguns minutos: além de todo o Rust, o `build.rs` empacota yt-dlp, Deno e FFmpeg em `.tar.zst`. As seguintes reaproveitam esses arquivos enquanto os motores não mudarem.

> [!TIP]
> Para mexer só na interface, `npm run dev` abre o frontend no navegador em `http://localhost:1420`. Fora do Tauri, a camada de IPC ([`src/lib/ipc.ts`](src/lib/ipc.ts)) responde com dados locais: dá para navegar pelas abas e ver o shader, mas sondagem e downloads exigem o app desktop.

### 5. Verificar tipos e rodar os testes

```powershell
# Verificação do TypeScript (tsc) e build de produção do frontend
npm run build

# Testes do frontend
npm test

# Testes em Rust
cargo test --manifest-path src-tauri/Cargo.toml
```

**Antes de um pull request**, rode o CI local. Ele lê os passos do [`ci.yml`](.github/workflows/ci.yml) e executa os mesmos comandos em cópias do projeto: os do Windows ali mesmo, os do Linux no WSL e a checagem de tipos do macOS, também no WSL.

```powershell
powershell -ExecutionPolicy Bypass -File scripts/ci-local.ps1
```

`-So front` roda só a parte rápida (versões, tipos, testes e tamanho do frontend), `-Ref <commit>` confere um commit em vez da pasta de trabalho e `-Listar` só mostra o que seria executado. As partes de Linux e macOS precisam do WSL com os pré-requisitos do Linux. O script não instala nada no sistema: o que faltar aparece como falha.

O GitHub Actions roda tudo de novo em máquinas limpas a cada push na `main` e em cada pull request, menos quando só a documentação muda. Três coisas só existem lá:

- os testes de mídia com encoders de CPU;
- os testes em Linux ARM64 e num Mac de verdade;
- os pacotes do Linux, montados, instalados e abertos em distribuições limpas (num pull request, só quando a mudança afeta os pacotes).

<details>
<summary><strong>O que os testes cobrem</strong></summary>

<br />

- classificação de links, bloqueio de DRM e extração de vários links de um texto colado;
- argumentos gerados para cada preset (snapshots com [insta](https://insta.rs/)) e bloqueio de flags perigosas;
- progresso monotônico com streams separados e com HLS;
- sanitização de nomes e de caminhos longos do Windows;
- formato Netscape de cookies, comparação de versões do yt-dlp e leitura de formatos verticais de Reels e do X;
- contraste WCAG dos seis temas;
- processos reais: no Windows, o filho nasce dentro do Job Object, roda até o fim depois de retomado e morre quando o Job fecha; no Linux e no macOS, cancelar encerra o grupo inteiro, inclusive os processos que o filho abriu;
- cookies: criptografia DPAPI de verdade no Windows, arquivos legíveis só pelo usuário no Linux e no macOS, migração dos `.txt` antigos e devolução dos cookies renovados pelo yt-dlp;
- arquivos com o mesmo nome: *Manter os dois* numera o download inteiro (vídeo e legendas juntos) sem tocar no arquivo antigo;
- Oficina: codec compatível com o contêiner no áudio *Original*, MP3 com a qualidade escolhida e mudança de velocidade sincronizada em vídeo;
- retomada: quais pastas temporárias podem ser limpas e a remoção restrita aos arquivos do item cancelado;
- atualização: comparação de versões, recusa de arquivo adulterado e troca do executável só com assinatura válida;
- instância única: a segunda abertura é recusada e acorda a primeira (evento nomeado no Windows, arquivo de trava e socket local no Linux e no macOS), e a versão nova espera a antiga fechar;
- protocolo de mídia restrito aos nomes que o app gera, e `settings.json` regravado sem apagar o anterior, abrindo também os ajustes de versões antigas;
- idioma: o idioma do sistema vira português, inglês ou espanhol, as mensagens seguem o idioma atual e os modelos de pasta aceitam campos em qualquer um dos três;
- banda: o pico dos últimos 7 dias descarta os dias que saíram da janela;
- celular: código de acesso e travas, isolamento entre aparelhos, limites, envios retomados e nomes de arquivo perigosos;
- acompanhamentos, agenda, cópia de segurança antes de migrar e abertura com o banco danificado;
- fila e Biblioteca com o disco cheio, arquivos travados e comandos ao mesmo tempo, sempre com a memória igual ao banco;
- o limitador de verdade: 20 MB a 2 MB/s em 10 s (±10%) e troca de limite no meio da transferência em menos de 1 s. Só esse teste leva uns 12 s.

</details>

### 6. Gerar o instalador

```powershell
npm run build:installer
```

| Arquivo gerado | O que é |
|---|---|
| `instalador\Boladao-Instalador.exe` | O instalador: o mesmo binário com o marcador `BOLADAO_INSTALL!` (16 bytes) no fim |
| `instalador\latest.json` | Versão, link e assinatura do instalador, lidos pela atualização automática |
| `dist\Boladao.exe` | O app avulso, que abre direto, sem instalar |

O script baixa os motores e roda `npm install` se faltar algo, compila com `tauri build --no-bundle` no perfil release (`lto = "fat"`, `codegen-units = 1`, `opt-level = 3`, `strip = true`, `panic = "abort"`) e grava os arquivos. Para gerar só o executável avulso, use `scripts/build-release.ps1`.

Se encontrar a chave privada de atualização (padrão `%USERPROFILE%\.boladao\updater.key`, ou o caminho em `BOLADAO_UPDATER_KEY`), ele assina o instalador e gera o `latest.json`. Sem a chave, o instalador sai normal, mas não serve como atualização.

No Linux e no macOS, depois de preparar os motores, o Tauri gera os pacotes:

```bash
# Linux: AppImage, .deb e .rpm da arquitetura da máquina, em src-tauri/target/release/bundle/
npx tauri build --bundles appimage,deb,rpm

# macOS: .app e .dmg universais (Apple Silicon e Intel); prepare os motores dos dois alvos antes
python3 scripts/fetch-binaries.py aarch64-apple-darwin
python3 scripts/fetch-binaries.py x86_64-apple-darwin
npx tauri build --target universal-apple-darwin --bundles app,dmg
```

Os pacotes ARM64 são compilados numa máquina ARM64, não por compilação cruzada. Os oficiais saem do Ubuntu 22.04, para abrir em qualquer distribuição com glibc 2.35 ou mais nova. [`scripts/test-linux-package.sh`](scripts/test-linux-package.sh) instala um pacote numa distribuição de verdade, em contêiner, e abre o app.

### Publicar uma versão

1. Suba a versão em `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock` e `src-tauri/tauri.conf.json`, e confira com `node scripts/build-check-versions.mjs`.
2. Rode `npm run build:candidate`. Ele faz um build limpo do instalador do Windows, assina e confere o resultado contra a chave pública do app. Exige a chave de atualização.
3. No GitHub, rode *Actions → Pacote macOS → Run workflow*. É a única receita que o CI não testa a cada push. Se faltar máquina macOS no dia da release, anexe os três arquivos do Mac já prontos e assinados no passo 4: o workflow percebe e pula essa parte.
4. Crie a release com a tag `v<versão>` e anexe o instalador e o `latest.json`:

```powershell
gh release create v<versão> instalador/Boladao-Instalador.exe instalador/latest.json `
  --title "Boladão v<versão>" --notes-file docs/NOTAS-<versão>.md
```

Os apps instalados leem `releases/latest/download/latest.json`, então só a release mais recente (fora de rascunho e pré-release) é oferecida.

Assim que a release é publicada, o workflow [`release.yml`](.github/workflows/release.yml) compila, testa e anexa os pacotes à mesma release:

| Sistema | Pacotes | Manifesto de atualização |
|---|---|---|
| Linux x86_64 | `Boladao-linux-x86_64.AppImage`, `Boladao-linux-amd64.deb`, `Boladao-linux-x86_64.rpm` | `latest-linux-x86_64.json` (AppImage) |
| Linux ARM64 | `Boladao-linux-aarch64.AppImage`, `Boladao-linux-arm64.deb`, `Boladao-linux-aarch64.rpm` | `latest-linux-aarch64.json` (AppImage) |
| macOS | `Boladao-macos.dmg` e `Boladao-macos.app.tar.gz`, usado pela atualização | `latest-macos.json` |

As receitas ficam em [`linux-packages.yml`](.github/workflows/linux-packages.yml), que o CI também usa, e em [`macos-package.yml`](.github/workflows/macos-package.yml). O que elas testam é o que a release assina e publica. O workflow de release exige o segredo `TAURI_SIGNING_PRIVATE_KEY` no repositório, com o conteúdo da chave de atualização; sem ele, para antes de compilar.

> [!WARNING]
> A chave privada de atualização fica fora do repositório e não pode se perder: os apps instalados só aceitam atualizações assinadas por ela. Faça um backup de `%USERPROFILE%\.boladao\updater.key` em lugar seguro. Se ela vazar ou sumir, a troca de chave exige uma versão instalada à mão.

### Atualizar os motores embutidos

As versões ficam fixadas em `vendor/manifest.json` (Windows) e em `vendor/<alvo>.json` (Linux e macOS), com URL, arquivo de checksum e SHA-256 de cada pacote. Para trocar uma versão, edite a entrada, rode `scripts/fetch-binaries.ps1 -Force` e compile de novo: o `build.rs` percebe a mudança e reempacota. Isso muda a versão que vai no instalador; depois de instalado, o próprio app atualiza o yt-dlp em *Ajustes → Componentes*.

<details>
<summary><strong>Problemas comuns</strong></summary>

<br />

| Sintoma | Causa e solução |
|---|---|
| `Motor ytdlp não encontrado em …` ao compilar | Os motores não foram baixados. Rode `scripts/fetch-binaries.ps1` no Windows ou `python3 scripts/fetch-binaries.py` no Linux e no macOS. |
| `SHA-256 inválido para ...` | O download veio diferente do esperado. Rode de novo (no Windows, com `-Force`); se persistir, confira o manifesto do seu sistema em `vendor/`. |
| `Port 1420 is already in use` | Outro processo está usando a porta do Vite, que roda com `strictPort`. Encerre-o e rode de novo. |
| ``linker `link.exe` not found`` | Falta a carga *Desenvolvimento para desktop com C++* do Visual Studio Build Tools. |
| Erro de política de execução do PowerShell | Os comandos acima já usam `-ExecutionPolicy Bypass`, que vale só para aquele processo. |
| Linux: janela em branco ou painéis que não aparecem | O Boladão já desliga o renderizador DMA-BUF do WebKitGTK, a causa mais comum (drivers NVIDIA, máquinas virtuais, WSL). Se ainda acontecer, abra com `WEBKIT_DISABLE_COMPOSITING_MODE=1`. |
| macOS: o build para no FFmpeg | Faltam as ferramentas de linha de comando do Xcode: rode `xcode-select --install` e repita `scripts/fetch-binaries.py`. |

</details>

<br />

## Arquitetura

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/arquitetura-escuro.svg" />
    <img src="docs/arquitetura-claro.svg" width="100%" alt="Arquitetura do Boladão. A interface (React 19 e TypeScript), o celular e o Modo Jogo falam com o backend em Rust, que cuida da fila, da Oficina, da Biblioteca e dos celulares e guarda os dados em SQLite. O backend manda argumentos tipados para yt-dlp, Deno e FFmpeg, que rodam sem shell e em grupo isolado. Todo o tráfego deles passa pelo limitador, um proxy local, antes da internet." />
  </picture>
</p>

A interface é React 19 com TypeScript, empacotada pelo Vite, com estado em Zustand e primitivos do Radix UI. O backend é Rust com Tauri 2 e Tokio: guarda fila e Biblioteca em SQLite (modo WAL), conversa com a interface por comandos tipados e eventos (`queue:changed`, `job:progress`, `limiter:stats` só quando os números mudam, `gamemode:changed`) e entrega capas, formas de onda e espectrogramas pelo protocolo `boladaomedia://`.

### Um executável, três modos

O mesmo `boladao.exe` é app, instalador e desinstalador:

- Com o marcador `BOLADAO_INSTALL!` nos últimos 16 bytes (ou com `--installer`, ou com "instal" ou "setup" no nome do arquivo), ele abre o instalador.
- Ao instalar, ele se copia sem o marcador para a pasta de destino e passa a abrir como app.
- O registro em *Aplicativos instalados* chama `Boladão.exe --uninstall`. O desinstalador se copia para `%TEMP%` e se reabre de lá com `--uninstall-from-temp`, para conseguir apagar o executável instalado.

Os motores viajam dentro do binário. O `build.rs` comprime cada componente em um `.tar.zst` (no Windows, os cerca de 381 MB viram 125 MB), e o código os inclui com `include_bytes!`. Na primeira abertura, eles são extraídos de forma atômica para `%LOCALAPPDATA%\Boladao\bin`, com a tela *Preparando os motores*. O bundle NSIS do `tauri.conf.json` fica desativado (`"active": false`): o instalador oficial é o próprio app.

### Garantias de segurança

**Processos e argumentos**

- **Sem shell no caminho da mídia.** yt-dlp, FFmpeg, FFprobe e Deno são iniciados direto com `Command::new` e uma lista de `OsString`, com `--` antes da URL e a flag `CREATE_NO_WINDOW`. Só links `http://` e `https://` passam.
- **Flags perigosas bloqueadas.** Os argumentos extras do usuário passam por `validate_extra_args`, que entende aspas, `--opção=valor`, abreviações e flags curtas agrupadas. Ele recusa o que executa programas (`--exec`, `--use-postprocessor`, `--plugin-dirs`), lê contas (`--cookies`, `--netrc`), muda o destino ou o tráfego (`-o`, `-P`, `--proxy`), carrega configuração de fora (`--config-locations`, `-a`), troca partes do yt-dlp (`-U`, `--remote-components`) ou quebraria a leitura do progresso (`--print`, `--dump-json`). A lista completa está em [`src-tauri/src/args/mod.rs`](src-tauri/src/args/mod.rs).
- **Nenhum processo órfão.** Cancelar, pausar ou fechar o app encerra a árvore inteira de processos de cada download. No Windows, isso é um Job Object com `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`: o processo nasce suspenso e só é retomado depois de entrar no grupo. Se a associação falhar, o download falha com erro, em vez de seguir solto. No Linux e no macOS, cada processo abre o próprio grupo, que leva junto o FFmpeg e o Deno iniciados pelo yt-dlp.
- **Uma instância por sessão.** Uma segunda abertura só traz para a frente a janela que já está aberta. Duas instâncias baixariam os mesmos itens duas vezes, nos mesmos arquivos.

**Contas, arquivos e atualizações**

- **Cookies protegidos.** Cookies de sessão valem como senha, então ficam guardados com a DPAPI no Windows (presos à sua conta de usuário), no Keychain no macOS e no chaveiro do sistema no Linux (ou, sem ele, num arquivo que só a sua conta lê). A cópia em texto que o yt-dlp exige existe só enquanto ele roda, e cópias esquecidas por um fechamento abrupto são apagadas na abertura seguinte.
- **Atualizações assinadas.** O app só instala um pacote cuja assinatura minisign confira com a chave pública embutida nele, e só de URLs das releases deste repositório. A assinatura é conferida no download e de novo antes de trocar o executável. No Linux, um pacote de outra arquitetura também é recusado.
- **Nomes que valem em qualquer disco.** `--windows-filenames` fica sempre ligado, inclusive no Linux e no macOS, para os arquivos copiarem sem erro para pendrives e HDs formatados no Windows. Nomes reservados (`CON`, `NUL`, `COM1`…) recebem um prefixo, e `--trim-filenames` respeita o `MAX_PATH` do Windows e os 255 bytes por nome dos outros. Arquivos com o mesmo nome seguem a política escolhida: *Manter os dois (2)*, *Substituir* ou *Pular*.

**Rede e interface**

- **Celular isolado.** O servidor do celular nasce desligado, só escuta numa rede IPv4 privada e fecha ao sair do app. O código de acesso faz esperar cada vez mais depois de um erro e trava depois de muitos, sem derrubar os celulares já conectados. Cada celular só alcança os próprios arquivos, envios e pedidos. Executáveis e scripts são recusados, e os arquivos recebidos ganham a marca de "baixado da internet" do Windows (`Zone.Identifier`).
- **Proxy com credencial.** O proxy de banda só aceita a credencial aleatória da sessão, comparada em tempo constante, e o comando equivalente copiado vem com ela mascarada.
- **IPC isolado.** [`src-tauri/capabilities/default.json`](src-tauri/capabilities/default.json) libera comandos só para a janela `main`. As janelas de login (`login-*`) usam um diretório de dados próprio e não têm acesso nenhum ao backend.
- **CSP restrita.** Só scripts da própria origem rodam. O protocolo `boladaomedia://` só responde à janela principal e só entrega as imagens que o próprio app gerou; o áudio e o vídeo dos players saem por uma autorização temporária, criada para cada arquivo aberto. No Linux, o WebKitGTK não toca mídia por um protocolo próprio, então os players leem os mesmos arquivos de um servidor em `127.0.0.1`, protegido por um segredo que muda a cada abertura.

### Onde ficam os dados

| O quê | Onde |
|---|---|
| App instalado | `%LOCALAPPDATA%\Programs\Boladão\Boladão.exe` |
| Músicas e vídeos (padrão) | `Músicas\Boladão` e `Vídeos\Boladão` |
| Configurações | `%APPDATA%\Boladao\settings.json` |
| Fila, Biblioteca, acompanhamentos e histórico dos celulares | `%APPDATA%\Boladao\boladao.db` (SQLite) |
| Cópias de segurança antes de cada versão nova (as 3 mais recentes) | `%APPDATA%\Boladao\backups\pre-<versão>-<data>` |
| Arquivos recebidos do celular (padrão) | `Downloads\Boladao - Recebidos` |
| Motores extraídos | `%LOCALAPPDATA%\Boladao\bin` |
| Capas, formas de onda e espectrogramas | `%LOCALAPPDATA%\Boladao\cache` |
| Cookies (criptografados) e perfis de login | `%LOCALAPPDATA%\Boladao\cookies` e `webview-profiles` |
| Atualização baixada, antes de instalar | `%LOCALAPPDATA%\Boladao\updates` |
| Modelo do Whisper | `%LOCALAPPDATA%\Boladao\models` |
| Arquivos temporários | `.boladao-tmp`, dentro da pasta de destino (no mesmo disco) |

No Linux, configurações e fila ficam em `~/.config/boladao`, e o resto (motores, cache, cookies sem chaveiro, atualizações, Whisper) em `~/.local/share/boladao`. No macOS, tudo fica em `~/Library/Application Support/Boladao`. As pastas de músicas e vídeos seguem as do sistema (no Mac, `Música` e `Filmes`).

<details>
<summary><strong>Estrutura do projeto</strong></summary>

<br />

```text
BOLADAO/
├── src/                        # Frontend: React 19 + TypeScript
│   ├── app/                    # Janela, notch, barra de status, comandos, avisos e celulares
│   ├── features/
│   │   ├── download/           # Campo de link, sondagem, presets, extras e Oficina
│   │   ├── queue/              # Fila agrupada, reordenação, acompanhamentos, agenda e ação ao concluir
│   │   ├── library/            # Biblioteca, detalhes do ffprobe e espectrograma
│   │   ├── studio/             # Oficina para arquivos do computador e players
│   │   ├── settings/           # Pastas, rede, Modo Jogo, contas, presets, aparência e componentes
│   │   └── installer/          # Telas do instalador e do desinstalador
│   ├── lib/                    # IPC tipado (com respostas locais fora do Tauri) e formatação
│   ├── mobile/                 # Página servida ao celular (build Vite separado)
│   ├── shader/                 # Shader GLSL, física do cursor e qualidade adaptativa
│   ├── i18n/                   # Textos da interface em português, inglês e espanhol
│   ├── stores/                 # Estado em Zustand (app, fila, limitador e ajustes)
│   ├── theme/tokens.css        # Tokens dos seis temas, tipografia, notch e painéis
│   ├── ui/                     # Componentes próprios: botões, campos, players e barras listradas
│   └── assets/fonts/           # Archivo e JetBrains Mono (variáveis, embutidas)
├── src-tauri/                  # Backend: Rust + Tauri 2
│   ├── build.rs                # Empacota os motores em .tar.zst (zstd 19 no release)
│   ├── capabilities/           # Permissões de IPC (só a janela main)
│   ├── linux/                  # Atalho do menu e licenças dos pacotes .deb e .rpm
│   ├── nsis/                   # Hooks do bundle NSIS (desativado)
│   ├── tests/                  # Testes de integração: segurança, integridade e atualização
│   └── src/
│       ├── args/               # Argumentos do yt-dlp, bloqueio de flags e snapshots
│       ├── bins/               # Extração, detecção de GPU e filtros, atualização do yt-dlp
│       ├── classify/           # Classificação local de links, dedup e DRM
│       ├── cookies/            # Janelas de login isoladas e cookies.txt (Netscape)
│       ├── errors/             # Tradução de erros do yt-dlp, com ação sugerida
│       ├── i18n/               # Idioma atual, detecção pelo sistema e a macro tr!
│       ├── gamemode/           # Detecção de jogo (Direct3D, tela cheia e .exe)
│       ├── installer/          # Modos instalador e desinstalador
│       ├── instance/           # Uma instância por sessão
│       ├── ipc/                # Comandos Tauri e arraste nativo de arquivos
│       ├── job/                # Execução de um download e progresso monotônico
│       ├── library/            # Biblioteca, ffprobe, LUFS, forma de onda e corte em 16 kHz
│       ├── limiter/            # Proxy local HTTP/CONNECT e token bucket
│       ├── mobile/             # Servidor do celular, pareamento, envios e conversas
│       ├── paths/              # Modelos de pasta, nomes do Windows e MAX_PATH
│       ├── probe/              # Sondagem com yt-dlp -J e cache
│       ├── queue/              # Agendador, prioridades, limites por site e novas tentativas
│       ├── spec/               # DownloadSpec, WorkshopSpec e presets nativos
│       ├── updater/            # Atualização automática pelas releases do GitHub (assinada)
│       ├── winproc/            # Job Objects, CREATE_NO_WINDOW e prioridade de processo
│       ├── workshop/           # Pipeline do FFmpeg
│       ├── agenda.rs           # Janelas de horário e limite por faixa
│       ├── backup.rs           # Exporta e importa presets, aparência e idioma
│       ├── follow.rs           # Acompanhamentos de playlists e canais
│       ├── linkdrop.rs         # Link arrastado para a janela no Windows
│       ├── maintenance.rs      # Cache, limpeza e relatório de diagnóstico
│       ├── output.rs           # Estimativa de tamanho das saídas
│       ├── playback.rs         # Áudio e vídeo dos players no Linux
│       ├── power.rs            # Ação ao concluir a fila
│       ├── remote_preview.rs   # Amostra de um link para os controles de corte
│       ├── settings.rs         # Ajustes, gravação atômica e teste de contraste WCAG
│       └── studio.rs           # Oficina para arquivos do computador
├── scripts/                    # Motores, builds, CI local e conferências de versão, tamanho e pacote
├── vendor/                     # Versões fixadas e SHA-256 dos motores, um manifesto por sistema
└── docs/                       # Guia do celular, notas das versões, desenho e capturas deste README
```

</details>

<br />

## Desempenho

| Medida | Resultado |
|---|---|
| Tamanho do instalador | cerca de 144 MB, com `lto = "fat"` e motores em zstd nível 19 |
| Abertura até o campo de link | 0,70 a 1,31 s; na primeira, que extrai os motores e indexa 10 mil itens da Biblioteca, 2,78 s |
| CPU com o app parado e o fundo animado na taxa do monitor (144 Hz) | 1,84% |
| CPU com a janela minimizada | 0,04% |
| CPU com Modo Jogo ou *Reduzir movimento* | 0,08% e 0,02% |
| Busca na Biblioteca com 10 mil itens (p95) | 150 ms na tela, 18,1 ms no backend |
| Comando mais lento entre a interface e o backend (p95) | 37 ms |
| Maior arquivo JavaScript | cerca de 370 kB no app e 300 kB na página do celular |
| Memória a mais ao mandar um arquivo de 2 GiB ao celular | +2,1 MiB (com um de 256 MiB, +0,5 MiB) |
| Testes | `cargo test`: mais de 580 no Windows e de 560 no Linux · `npm test`: mais de 560 |

<sub>Medições no Windows 11 x64, num perfil novo. A CPU e a memória somam o app e os processos do WebView2; a CPU é a porcentagem da máquina inteira (12 núcleos lógicos).</sub>

<br />

## Perguntas frequentes

<details>
<summary><strong>O Windows ou o Mac disse que o app não é confiável. É seguro?</strong></summary>

<br />

O aviso aparece porque o app não tem os certificados pagos de assinatura que o Windows e o macOS procuram, e não porque algo foi encontrado nele. O código está todo aqui, e cada atualização só entra se a assinatura do próprio Boladão conferir. A liberação é feita uma vez: veja o passo a passo do [Windows](#windows) e do [macOS](#macos).

</details>

<details>
<summary><strong>O app envia algum dado para fora?</strong></summary>

<br />

Não há telemetria. Fora os sites de onde você baixa (e as janelas de login, quando você as abre), o app só se conecta a:

- GitHub, para conferir e baixar versões novas do Boladão (ao abrir e a cada 6 horas), para a verificação semanal de versões do yt-dlp e para a atualização dele, quando você aceita;
- SponsorBlock, para buscar os trechos marcados do vídeo, se você ligar essa opção;
- Hugging Face, para baixar o modelo do Whisper, se você ligar a transcrição;
- Microsoft, pelo instalador oficial do WebView2, se ele estiver faltando no Windows.

</details>

<details>
<summary><strong>Um site parou de funcionar. E agora?</strong></summary>

<br />

Os sites mudam com frequência, e o yt-dlp acompanha. Abra *Ajustes → Componentes* e clique em **Atualizar yt-dlp**. Se a versão nova não resolver, tente o *Canal Nightly*, que recebe as correções antes. Não precisa esperar uma versão nova do Boladão.

</details>

<details>
<summary><strong>Dá para usar o celular fora de casa?</strong></summary>

<br />

Não. O celular e o computador precisam estar na mesma rede, porque a conexão nunca passa pela internet nem por um servidor nosso. O computador pode estar no cabo e o celular no Wi-Fi.

</details>

<details>
<summary><strong>Posso usar minha conta do YouTube?</strong></summary>

<br />

Pode, com cuidado. Usar uma conta logada com o yt-dlp pode levar a restrições nessa conta, então use só quando precisar (restrição de idade, conteúdo para membros) e, de preferência, com uma conta secundária. Prefira os cookies do Firefox ou um `cookies.txt`: no Chrome e no Edge (v127+), a criptografia *App-Bound* impede que outros programas leiam os cookies.

</details>

<details>
<summary><strong>Por que o instalador tem 144 MB?</strong></summary>

<br />

Porque yt-dlp, Deno e FFmpeg vão comprimidos dentro dele. Em troca, não há nada para baixar ou configurar depois.

</details>

<details>
<summary><strong>Para que serve o Deno?</strong></summary>

<br />

O yt-dlp usa um runtime JavaScript externo para lidar com o JavaScript de alguns sites, como o YouTube. O Boladão embute o Deno e o entrega ao yt-dlp com `--js-runtimes`.

</details>

<br />

## Limitações conhecidas

O que muda de um sistema para outro:

| | Windows | Linux | macOS |
|---|---|---|---|
| Atualização automática | sim | só no AppImage | sim |
| Modo Jogo automático | tela cheia e lista de jogos | lista de jogos (os do Proton aparecem com o nome do `.exe`) | lista de jogos |
| Conversão de vídeo na GPU | NVENC, Quick Sync e AMF | NVENC e, em x86_64 com o oneVPL instalado, Quick Sync | VideoToolbox |
| Transcrição (experimental) | sim | não | não |
| Mudar o tom e gravar legenda na imagem | sim | sim | não |

- **DRM.** Spotify, Netflix, Disney+, Prime Video, Apple Music, Apple TV, Deezer e Tidal usam DRM e não são suportados pelo yt-dlp. O app reconhece esses links e avisa na hora.
- **Cookies do Chrome e do Edge.** A criptografia *App-Bound* desses navegadores (v127+) impede a leitura dos cookies por outros programas no Windows. Para o YouTube, use o Firefox ou um `cookies.txt`; para as outras plataformas, a janela de login em *Ajustes → Contas*.
- **Transcrição.** O modelo `base` do Whisper (~148 MB) não vai no instalador. Ele é baixado do Hugging Face na primeira vez em que a transcrição roda, ou antes, em *Ajustes → Componentes → Modelos de transcrição*, onde também pode ser removido.
- **Celular.** A conexão usa HTTP sem criptografia e aceita até 4 aparelhos ao mesmo tempo. Em redes de convidados ou com isolamento entre aparelhos, o celular não enxerga o computador. No iPhone, o volume do player fica nas teclas do aparelho, porque o Safari não deixa a página mudá-lo.
- **Linux sem GPU compatível.** Placas AMD e máquinas ARM64 sem NVIDIA, como um Raspberry Pi, convertem vídeo na CPU, com o motivo à vista, e demoram mais.
- **Codecs no Linux.** Com o `.deb` e o `.rpm`, os players usam os codecs da distribuição, que o gerenciador instala junto. O H.264 toca assim; um vídeo em HEVC, no Fedora e no openSUSE, toca só o som, e o app avisa e oferece **Criar prévia**. Baixar e converter não dependem disso. O AppImage leva os próprios codecs.
- **Linux sem chaveiro.** Num sistema sem GNOME Keyring nem KWallet, os cookies ficam num arquivo legível só pela sua conta, e não criptografados.
- **macOS sem notarização.** Como cada versão tem uma assinatura local nova, o macOS pode pedir de novo acesso aos cookies salvos no Keychain depois de uma atualização.
- **Oficina no macOS.** O FFmpeg do Mac é compilado só com o essencial: x264, LAME, Opus e VideoToolbox. Vídeos que já estão em AV1 não podem ser recodificados lá, porque falta um decodificador de AV1 por software.

<br />

## Contribuindo

- **Bugs e ideias:** use os modelos de [bug](https://github.com/aekasota/BOLADAO/issues/new?template=bug_report.md) e de [melhoria](https://github.com/aekasota/BOLADAO/issues/new?template=feature_request.md). Em bugs de download, inclua o log do item (**Detalhes e log**, na **Fila**) e a saída de *Ajustes → Componentes → Testar motores*.
- **Antes do pull request:** `scripts/ci-local.ps1` precisa passar (veja [Verificar tipos e rodar os testes](#5-verificar-tipos-e-rodar-os-testes)). Sem Windows, rode pelo menos `npm run build`, `npm test` e `cargo test`.
- **Texto da interface:** português do Brasil, no tom do app: frases curtas, sem jargão e com uma ação quando algo dá errado. Todo texto visível existe nos três idiomas:
  - os compartilhados moram em [`src/i18n/`](src/i18n/) (`pt.ts` é a referência; o TypeScript acusa qualquer chave que falte em `en.ts` ou `es.ts`);
  - os de uma tela só ficam no próprio componente, com `w(pt, en, es)`;
  - as mensagens do backend usam a macro `tr!(pt, en, es)`.
- **Cores:** só pelos tokens de [`src/theme/tokens.css`](src/theme/tokens.css). Ao mudar um tema, atualize também as cores do shader em [`src/shader/physics.ts`](src/shader/physics.ts) e a tabela do teste de contraste em [`src-tauri/src/settings.rs`](src-tauri/src/settings.rs), porque o teste não lê o CSS. Um tema novo entra ainda no `ThemeId` ([`src/lib/ipc.ts`](src/lib/ipc.ts) e `settings.rs`) e no seletor de [`SettingsTab.tsx`](src/features/settings/SettingsTab.tsx).
- **Argumentos do yt-dlp:** os snapshots em `src-tauri/src/args/snapshots/` acusam qualquer mudança. Revise com `cargo insta review` (instale com `cargo install cargo-insta`).

<br />

## Licença e créditos

O código do Boladão é distribuído sob a licença [MIT](LICENSE).

Os binários publicados em *Releases* incluem ferramentas de terceiros, baixadas das origens abaixo e verificadas por SHA-256 durante o build. Cada uma segue a própria licença:

| Componente | Versão fixada | Licença | Origem |
|---|---|---|---|
| yt-dlp | `2026.12.12` | Unlicense (o executável leva partes em GPLv3+) | [yt-dlp/yt-dlp](https://github.com/yt-dlp/yt-dlp) |
| Deno | `2.9.8` | MIT | [denoland/deno](https://github.com/denoland/deno) |
| FFmpeg e FFprobe, Windows (`full_build-shared`) | `9.0.2` | GPLv3 | [GyanD/codexffmpeg](https://github.com/GyanD/codexffmpeg) |
| FFmpeg e FFprobe, Linux (`linux64-gpl-shared` e `linuxarm64-gpl-shared`) | `9.0.2` | GPLv3 | [BtbN/FFmpeg-Builds](https://github.com/BtbN/FFmpeg-Builds) |
| FFmpeg e FFprobe, macOS (compilado com x264, LAME e Opus) | `8.1.2` | GPLv2 | [ffmpeg.org](https://ffmpeg.org/download.html#releases) |
| Bootstrapper do Microsoft Edge WebView2 | Evergreen | Termos da Microsoft | [Microsoft WebView2](https://developer.microsoft.com/pt-br/microsoft-edge/webview2/) |

O porte para macOS partiu do estudo do fork [mecBOLADAO](https://github.com/leonardobluestriker/mecBOLADAO), da STRIKER Code Team, que mostrou o caminho para os processos, o Keychain, os motores nativos e a receita de compilação do FFmpeg.

As fontes [Archivo](https://github.com/Omnibus-Type/Archivo) e [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono) vão embutidas no app e são distribuídas sob a SIL Open Font License 1.1.

No tema Nostalgia, os degradês das janelas, da barra de tarefas, dos botões e das barras de progresso partem de dois projetos livres, os dois sob a licença MIT: [winXP](https://github.com/ShizukuIchi/winXP), de Shizuku Yang, e [XP.css](https://github.com/botoxparty/XP.css), de Adam Hammad e Jordan Scales.

<details>
<summary>Aviso de licença dos dois projetos</summary>

```text
winXP: Copyright (c) 2019 Shizuku Yang
XP.css: Copyright 2020 Adam Hammad, Jordan Scales

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

</details>

> **Uso responsável:** o Boladão é uma ferramenta de uso pessoal para arquivar, estudar e editar mídia no seu computador. Respeite os direitos autorais e os termos de uso das plataformas de onde você baixa conteúdo.

<br />

<div align="center">
  <sub>Feito por <a href="https://github.com/aekasota">@aekasota</a> · Licença MIT</sub>
</div>
