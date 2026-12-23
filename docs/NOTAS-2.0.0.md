# Boladão 2.0.0

[Português](#português) · [English](#english) · [Español](#español)

## Português

A maior atualização do Boladão até aqui:

- **O celular faz parte do app.** Até 4 celulares na mesma rede conversam com o computador: peça downloads sem ir até ele, mande e receba arquivos.
- **A Oficina edita os seus arquivos.** Corte vários trechos, junte vídeos e exporte em formatos diferentes de uma vez.
- **O Boladão trabalha sozinho.** Acompanha playlists e canais, segue uma agenda e pode desligar o computador quando a fila termina.
- **Mais Linux.** Pacote `.rpm` e versões para ARM64, além do AppImage e do `.deb`.
- **Mais firme no dia a dia.** As conversões de vídeo usam a placa de vídeo, a Fila aguenta mil itens e o banco ganha uma cópia antes de cada versão nova.

### Qual arquivo baixar

| Sistema | Arquivo |
|---|---|
| Windows 10 e 11 | `Boladao-Instalador.exe` |
| macOS 12 ou mais novo | `Boladao-macos.dmg` |
| Ubuntu, Debian, Mint, Pop!_OS | `Boladao-linux-amd64.deb` · ARM64: `Boladao-linux-arm64.deb` |
| Fedora, openSUSE | `Boladao-linux-x86_64.rpm` · ARM64: `Boladao-linux-aarch64.rpm` |
| Arch e outras distribuições | `Boladao-linux-x86_64.AppImage` · ARM64: `Boladao-linux-aarch64.AppImage` |

Quem já tem o Boladão no Windows, no macOS ou em AppImage não precisa baixar nada: a atualização chega sozinha.

### Novidades

**Celular**

- **Conversas.** Cada celular conectado vira uma conversa no painel **Celulares**, com textos, links, pedidos de download e arquivos nos dois sentidos. O histórico fica só no computador, e cada celular vê só o que é dele.
- **Baixar sem ir ao computador.** Os downloads pedidos pelo celular entram direto na fila, sem aprovação no computador, e o que a Biblioteca já tem é enviado na hora. *Ajustes → Celular* pode voltar a pedir aprovação.
- **As opções do desktop.** Formatos, presets, trechos, capa, legendas e destino seguem as mesmas regras do computador, e o que não estiver disponível aparece com o motivo.
- **Receber com um clique.** Arquivos enviados pelo celular entram com **Aceitar**, direto na pasta de *Ajustes → Celular*. **Alterar destino** vale só para aquele envio.
- **Sem perder o que já foi enviado.** Se a tela apagar ou o Wi-Fi cair, o envio continua sozinho de onde parou. Durante o Modo Jogo, ele espera e segue depois.

**No computador**

- **Oficina para arquivos do computador.** <kbd>Ctrl</kbd> + <kbd>O</kbd> abre arquivos para cortar, juntar e exportar, sem alterar o original.
- **Acompanhamentos.** Playlists e canais conferidos no intervalo ou nos dias escolhidos, com filtros, preset e pasta próprios.
- **Agenda e ação ao concluir.** Janelas de horário com limite de banda, downloads agendados e a opção de suspender ou desligar o computador quando a fila termina, com 60 s para cancelar.
- **Comandos e avisos.** Central de comandos em <kbd>Ctrl</kbd> + <kbd>K</kbd>, atalhos que podem ser trocados, avisos no sino do rodapé e *Backup e favoritos*, que leva presets, aparência e idioma para outro computador, sem contas nem caminhos.
- **Players próprios.** Áudio e vídeo com os controles do Boladão em todas as telas.

**Linux**

- **Pacote `.rpm`** para Fedora e openSUSE.
- **ARM64** nos três formatos: AppImage, `.deb` e `.rpm`, com as mesmas versões dos motores do x86_64. O AppImage de ARM64 também se atualiza sozinho.
- **Placa de vídeo no Linux.** A conversão usa placas NVIDIA e, em x86_64 com o oneVPL instalado, o vídeo Intel. Nas outras máquinas, como um Raspberry Pi, ela usa a CPU.

### Melhorias

- **Interface.** Caixas de seleção, campos numéricos, painéis recolhíveis e barras de progresso próprios em todas as telas e nos cinco temas. Nenhum controle muda de tamanho ou de lugar ao ser selecionado.
- **Vídeo na GPU.** As conversões de vídeo usam o encoder da placa de vídeo (NVENC, Quick Sync ou AMF; VideoToolbox no Mac). A CPU só entra com o motivo à vista, como no limite de tamanho, que precisa de duas passadas exatas. Se a GPU falhar, a Fila oferece **Tentar na CPU**.
- **Desempenho.** A Fila continua fluida com mil itens e downloads em andamento. Medido no Windows 11: 1,84% de CPU com o app parado e o fundo animado, busca em 10 mil itens da Biblioteca em 144 ms (mediana) e 2,1 MiB de memória a mais para mandar 2 GiB ao celular. Os quadros do fundo podem ser limitados em *Ajustes → Aparência*.
- **Oficina.** Capa embutida preservada ao converter áudio, limite único de 60 s para GIF, tamanho máximo em qualquer valor, rotação respeitada ao juntar vídeos e erros do FFmpeg com a causa e o que fazer.
- **Fila.** Quando a Oficina falha, o arquivo baixado fica guardado, com **Manter original** e **Descartar**.
- **Biblioteca.** Um arquivo que mudou de lugar pode ser ligado de novo ao item, e *Metadados* edita título, artista, álbum e capa em cópias novas, sem recodificar.
- **Tamanhos.** O app usa base decimal em toda parte, então os "25 MB" de um limite batem com o arquivo pronto.

### Correções

- O app abre mesmo com o banco somente leitura, danificado ou com o disco cheio, explica o que houve e oferece **Mostrar pasta do perfil**.
- Antes de cada versão nova, o app guarda uma cópia do banco e dos ajustes (as três mais recentes).
- Cancelar, remover ou limpar itens da Fila apaga os temporários do download, inclusive os parciais. As sobras deixadas pela 1.3.0 são limpas na abertura.
- No Windows, arrastar um item da Fila não mudava a ordem, e soltar um link na janela não fazia nada. Os dois funcionam agora.
- Itens de playlist mostram a capa na Fila e na Biblioteca, em vez de uma imagem quebrada.
- A Biblioteca aberta mostra na hora o download que acabou de terminar.
- Fora dos campos de texto, <kbd>Ctrl</kbd> + <kbd>P</kbd>, <kbd>F5</kbd>, <kbd>Ctrl</kbd> + <kbd>R</kbd> e o menu de contexto do navegador não aparecem mais. No macOS, os atalhos mostram <kbd>⌘</kbd>.
- No macOS 12 e nas versões 13.0 a 13.2, a janela abria em branco.
- No Linux e no macOS, títulos com emoji ou letras estilizadas podiam fazer o download falhar.
- No AppImage, **Mostrar na pasta** e os links não abriam em distribuições mais novas que o Ubuntu 22.04.
- No GNOME sem extensão de bandeja, a janela sumia ao fechar com downloads em andamento. Agora ela é minimizada.

### Segurança

- Arquivos recebidos do celular ganham a marca de "baixado da internet" do Windows, executáveis e scripts são recusados e as pastas do sistema ficam fora do alcance.
- O código de acesso do celular tem espera por endereço e trava depois de muitos erros, até alguém gerar outro código no computador.
- Mais argumentos do yt-dlp que executam programas, leem contas ou mudam o próprio yt-dlp ficam bloqueados nos extras, inclusive abreviados.
- O atualizador recusa versões de pré-lançamento, limita o tamanho e o tempo do download, troca o arquivo de forma atômica no Linux e avisa quando o app está numa pasta sem permissão de gravação ou, no macOS, numa imagem de disco.

### Para quem atualiza

- **O que continua.** Fila, Biblioteca, presets e ajustes. A cópia de segurança fica na pasta de configuração do Boladão (no Windows, `%APPDATA%\Boladao\backups\pre-2.0.0-<data>`).
- **Quem se atualiza sozinho.** Windows (desde a 1.1.0), macOS e AppImage. Quem usa o `.deb` ou o `.rpm` instala o arquivo novo por cima.
- **Requisitos.** Windows 10 ou 11 de 64 bits; Linux x86_64 ou ARM64 com glibc 2.35 ou mais nova e WebKitGTK 4.1 (o AppImage já traz o dele); macOS 12 ou mais novo. O executável do Windows não tem assinatura Authenticode e o app do Mac não é notarizado, então o SmartScreen e o Gatekeeper pedem uma confirmação na primeira abertura.

## English

The biggest Boladão update so far:

- **Your phone is part of the app.** Up to 4 phones on the same network talk to the computer: ask for downloads without walking over to it, send and receive files.
- **The Workshop edits your own files.** Cut several clips, join videos and export them in different formats at once.
- **Boladão works on its own.** It follows playlists and channels, keeps a schedule and can shut down the computer when the queue ends.
- **More Linux.** An `.rpm` package and ARM64 builds, alongside the AppImage and the `.deb`.
- **Sturdier day to day.** Video conversions use the graphics card, the Queue handles a thousand items and the database is backed up before each new version.

### Which file to download

| System | File |
|---|---|
| Windows 10 and 11 | `Boladao-Instalador.exe` |
| macOS 12 or newer | `Boladao-macos.dmg` |
| Ubuntu, Debian, Mint, Pop!_OS | `Boladao-linux-amd64.deb` · ARM64: `Boladao-linux-arm64.deb` |
| Fedora, openSUSE | `Boladao-linux-x86_64.rpm` · ARM64: `Boladao-linux-aarch64.rpm` |
| Arch and other distributions | `Boladao-linux-x86_64.AppImage` · ARM64: `Boladao-linux-aarch64.AppImage` |

If you already have Boladão on Windows, macOS or as an AppImage, there is nothing to download: the update arrives on its own.

### What's new

**Phone**

- **Conversations.** Each connected phone becomes a conversation in the **Phones** panel, with texts, links, download requests and files in both directions. The history stays on the computer only, and each phone sees only its own items.
- **Download without going to the computer.** Downloads asked from the phone go straight into the queue, without approval on the computer, and anything the Library already has is sent right away. *Settings → Phone* can ask for approval again.
- **The desktop options.** Formats, presets, clips, cover, subtitles and destination follow the same rules as on the computer, and anything unavailable shows the reason.
- **Receive in one click.** Files sent from the phone arrive with **Accept**, straight into the folder set in *Settings → Phone*. **Change destination** applies to that upload only.
- **Nothing sent twice.** If the screen turns off or the Wi-Fi drops, the upload goes on by itself from where it stopped. During Game Mode, it waits and continues afterwards.

**On the computer**

- **Workshop for files on your computer.** <kbd>Ctrl</kbd> + <kbd>O</kbd> opens files to cut, join and export, without changing the original.
- **Following.** Playlists and channels checked at the interval or on the days you choose, with their own filters, preset and folder.
- **Schedule and finish action.** Time windows with bandwidth limits, scheduled downloads and the option to sleep or shut down the computer when the queue ends, with 60 s to cancel.
- **Commands and notifications.** A command center on <kbd>Ctrl</kbd> + <kbd>K</kbd>, shortcuts you can change, notifications in the footer bell and *Backup and favorites*, which takes presets, appearance and language to another computer, without accounts or paths.
- **Built-in players.** Audio and video play with Boladão's own controls on every screen.

**Linux**

- **An `.rpm` package** for Fedora and openSUSE.
- **ARM64** in all three formats: AppImage, `.deb` and `.rpm`, with the same engine versions as x86_64. The ARM64 AppImage also updates itself.
- **Graphics cards on Linux.** Conversion uses NVIDIA cards and, on x86_64 with oneVPL installed, Intel graphics. Other machines, such as a Raspberry Pi, use the CPU.

### Improvements

- **Interface.** Custom checkboxes, number fields, collapsible panels and progress bars on every screen and in all five themes. No control changes size or position when selected.
- **Video on the GPU.** Video conversions use the graphics card's encoder (NVENC, Quick Sync or AMF; VideoToolbox on the Mac). The CPU only steps in with a visible reason, such as a size limit, which needs two exact passes. If the GPU fails, the Queue offers **Try on the CPU**.
- **Performance.** The Queue stays smooth with a thousand items and downloads running. Measured on Windows 11: 1.84% CPU with the app idle and the animated background, a 10,000-item Library search in 144 ms (median) and 2.1 MiB of extra memory to send 2 GiB to the phone. The background frame rate can be capped in *Settings → Appearance*.
- **Workshop.** The embedded cover is kept when converting audio, GIFs have a single 60 s limit, the maximum size takes any value, rotation is respected when joining videos, and FFmpeg errors show the cause and what to do.
- **Queue.** When the Workshop fails, the downloaded file is kept, with **Keep original** and **Discard**.
- **Library.** A file that moved can be linked to its item again, and *Metadata* edits title, artist, album and cover in new copies, without re-encoding.
- **Sizes.** The app uses decimal units everywhere, so a "25 MB" limit matches the finished file.

### Fixes

- The app opens even when the database is read-only, damaged or the disk is full, explains what happened and offers **Show profile folder**.
- Before each new version, the app keeps a copy of the database and settings (the three most recent).
- Canceling, removing or clearing Queue items deletes the download's temporary files, partial ones included. Leftovers from 1.3.0 are cleaned up at launch.
- On Windows, dragging a Queue item did not change the order, and dropping a link on the window did nothing. Both work now.
- Playlist items show their cover in the Queue and the Library instead of a broken image.
- With the Library open, a download shows up as soon as it finishes.
- Outside text fields, <kbd>Ctrl</kbd> + <kbd>P</kbd>, <kbd>F5</kbd>, <kbd>Ctrl</kbd> + <kbd>R</kbd> and the browser context menu no longer appear. On macOS, shortcuts show <kbd>⌘</kbd>.
- On macOS 12 and versions 13.0 to 13.2, the window opened blank.
- On Linux and macOS, titles with emoji or styled letters could make the download fail.
- In the AppImage, **Show in folder** and links did not open on distributions newer than Ubuntu 22.04.
- On GNOME without a tray extension, the window vanished when closed with downloads running. It is now minimized.

### Security

- Files received from the phone get the Windows "downloaded from the internet" mark, executables and scripts are refused, and system folders stay out of reach.
- The phone access code waits per address and locks after many errors until someone generates a new code on the computer.
- More yt-dlp arguments that run programs, read accounts or change yt-dlp itself are blocked in the extras, abbreviated forms included.
- The updater refuses pre-release versions, limits download size and time, replaces the file atomically on Linux and warns when the app sits in a folder it can't write to or, on macOS, in a disk image.

### Updating

- **What stays.** Queue, Library, presets and settings. The backup is in Boladão's configuration folder (on Windows, `%APPDATA%\Boladao\backups\pre-2.0.0-<date>`).
- **What updates itself.** Windows (since 1.1.0), macOS and the AppImage. With the `.deb` or the `.rpm`, install the new file over the old one.
- **Requirements.** 64-bit Windows 10 or 11; Linux x86_64 or ARM64 with glibc 2.35 or newer and WebKitGTK 4.1 (the AppImage brings its own); macOS 12 or newer. The Windows executable has no Authenticode signature and the Mac app isn't notarized, so SmartScreen and Gatekeeper ask for confirmation on first launch.

## Español

La mayor actualización de Boladão hasta ahora:

- **El teléfono es parte de la app.** Hasta 4 teléfonos en la misma red conversan con el equipo: pide descargas sin ir hasta él, envía y recibe archivos.
- **El Taller edita tus propios archivos.** Haz varios cortes, une videos y expórtalos en distintos formatos a la vez.
- **Boladão trabaja solo.** Sigue playlists y canales, respeta un horario y puede apagar el equipo cuando termina la cola.
- **Más Linux.** Paquete `.rpm` y versiones para ARM64, además del AppImage y del `.deb`.
- **Más firme en el día a día.** Las conversiones de video usan la tarjeta gráfica, la Cola aguanta mil elementos y la base de datos se copia antes de cada versión nueva.

### Qué archivo descargar

| Sistema | Archivo |
|---|---|
| Windows 10 y 11 | `Boladao-Instalador.exe` |
| macOS 12 o más reciente | `Boladao-macos.dmg` |
| Ubuntu, Debian, Mint, Pop!_OS | `Boladao-linux-amd64.deb` · ARM64: `Boladao-linux-arm64.deb` |
| Fedora, openSUSE | `Boladao-linux-x86_64.rpm` · ARM64: `Boladao-linux-aarch64.rpm` |
| Arch y otras distribuciones | `Boladao-linux-x86_64.AppImage` · ARM64: `Boladao-linux-aarch64.AppImage` |

Si ya tienes Boladão en Windows, en macOS o como AppImage, no hace falta descargar nada: la actualización llega sola.

### Novedades

**Teléfono**

- **Conversaciones.** Cada teléfono conectado se convierte en una conversación en el panel **Teléfonos**, con textos, enlaces, solicitudes de descarga y archivos en ambos sentidos. El historial queda solo en el equipo, y cada teléfono ve solo lo suyo.
- **Descargar sin ir al equipo.** Las descargas pedidas desde el teléfono entran directo en la cola, sin aprobación en el equipo, y lo que la Biblioteca ya tiene se envía al instante. *Ajustes → Teléfono* puede volver a pedir aprobación.
- **Las opciones del escritorio.** Formatos, presets, cortes, portada, subtítulos y destino siguen las mismas reglas que en el equipo, y lo que no esté disponible muestra el motivo.
- **Recibir con un clic.** Los archivos enviados desde el teléfono llegan con **Aceptar**, directo a la carpeta de *Ajustes → Teléfono*. **Cambiar destino** vale solo para ese envío.
- **Sin perder lo ya enviado.** Si la pantalla se apaga o se corta el Wi-Fi, el envío continúa solo desde donde quedó. Durante el Modo Juego, espera y sigue después.

**En el equipo**

- **Taller para archivos del equipo.** <kbd>Ctrl</kbd> + <kbd>O</kbd> abre archivos para cortar, unir y exportar, sin cambiar el original.
- **Seguimiento.** Playlists y canales revisados en el intervalo o los días que elijas, con filtros, preset y carpeta propios.
- **Horario y acción al terminar.** Franjas horarias con límite de banda, descargas programadas y la opción de suspender o apagar el equipo cuando termina la cola, con 60 s para cancelar.
- **Comandos y avisos.** Centro de comandos en <kbd>Ctrl</kbd> + <kbd>K</kbd>, atajos que se pueden cambiar, avisos en la campana del pie y *Copia y favoritos*, que lleva presets, apariencia e idioma a otro equipo, sin cuentas ni rutas.
- **Reproductores propios.** Audio y video con los controles de Boladão en todas las pantallas.

**Linux**

- **Paquete `.rpm`** para Fedora y openSUSE.
- **ARM64** en los tres formatos: AppImage, `.deb` y `.rpm`, con las mismas versiones de los motores que x86_64. El AppImage de ARM64 también se actualiza solo.
- **Tarjeta gráfica en Linux.** La conversión usa tarjetas NVIDIA y, en x86_64 con oneVPL instalado, gráficos Intel. Las demás máquinas, como una Raspberry Pi, usan la CPU.

### Mejoras

- **Interfaz.** Casillas, campos numéricos, paneles plegables y barras de progreso propios en todas las pantallas y en los cinco temas. Ningún control cambia de tamaño ni de lugar al seleccionarlo.
- **Video en la GPU.** Las conversiones de video usan el codificador de la tarjeta gráfica (NVENC, Quick Sync o AMF; VideoToolbox en Mac). La CPU solo entra con el motivo a la vista, como en el límite de tamaño, que necesita dos pasadas exactas. Si la GPU falla, la Cola ofrece **Intentar en la CPU**.
- **Rendimiento.** La Cola sigue fluida con mil elementos y descargas en curso. Medido en Windows 11: 1,84% de CPU con la app en reposo y el fondo animado, búsqueda en 10.000 elementos de la Biblioteca en 144 ms (mediana) y 2,1 MiB de memoria extra para enviar 2 GiB al teléfono. Los cuadros del fondo se pueden limitar en *Ajustes → Apariencia*.
- **Taller.** La portada incrustada se conserva al convertir audio, los GIF tienen un límite único de 60 s, el tamaño máximo acepta cualquier valor, la rotación se respeta al unir videos y los errores de FFmpeg muestran la causa y qué hacer.
- **Cola.** Cuando el Taller falla, el archivo descargado se guarda, con **Conservar original** y **Descartar**.
- **Biblioteca.** Un archivo que cambió de lugar se puede volver a vincular a su elemento, y *Metadatos* edita título, artista, álbum y portada en copias nuevas, sin recodificar.
- **Tamaños.** La app usa base decimal en todas partes, así que los "25 MB" de un límite coinciden con el archivo final.

### Correcciones

- La app abre aunque la base de datos esté en solo lectura, dañada o con el disco lleno, explica qué pasó y ofrece **Mostrar carpeta del perfil**.
- Antes de cada versión nueva, la app guarda una copia de la base de datos y de los ajustes (las tres más recientes).
- Cancelar, quitar o limpiar elementos de la Cola borra los temporales de la descarga, incluidos los parciales. Los restos que dejó la 1.3.0 se limpian al abrir.
- En Windows, arrastrar un elemento de la Cola no cambiaba el orden, y soltar un enlace en la ventana no hacía nada. Ahora funcionan los dos.
- Los elementos de una lista muestran su portada en la Cola y en la Biblioteca, en lugar de una imagen rota.
- Con la Biblioteca abierta, una descarga aparece en cuanto termina.
- Fuera de los campos de texto, <kbd>Ctrl</kbd> + <kbd>P</kbd>, <kbd>F5</kbd>, <kbd>Ctrl</kbd> + <kbd>R</kbd> y el menú contextual del navegador ya no aparecen. En macOS, los atajos muestran <kbd>⌘</kbd>.
- En macOS 12 y en las versiones 13.0 a 13.2, la ventana se abría en blanco.
- En Linux y macOS, los títulos con emojis o letras estilizadas podían hacer fallar la descarga.
- En el AppImage, **Mostrar en la carpeta** y los enlaces no se abrían en distribuciones más nuevas que Ubuntu 22.04.
- En GNOME sin extensión de bandeja, la ventana desaparecía al cerrarla con descargas en curso. Ahora se minimiza.

### Seguridad

- Los archivos recibidos del teléfono llevan la marca de "descargado de internet" de Windows, se rechazan ejecutables y scripts, y las carpetas del sistema quedan fuera de alcance.
- El código de acceso del teléfono tiene espera por dirección y se bloquea tras muchos errores, hasta que alguien genere otro código en el equipo.
- Se bloquean en los extras más argumentos de yt-dlp que ejecutan programas, leen cuentas o cambian el propio yt-dlp, también en forma abreviada.
- El actualizador rechaza versiones preliminares, limita el tamaño y el tiempo de la descarga, reemplaza el archivo de forma atómica en Linux y avisa cuando la app está en una carpeta sin permiso de escritura o, en macOS, en una imagen de disco.

### Al actualizar

- **Lo que se conserva.** Cola, Biblioteca, presets y ajustes. La copia de seguridad queda en la carpeta de configuración de Boladão (en Windows, `%APPDATA%\Boladao\backups\pre-2.0.0-<fecha>`).
- **Lo que se actualiza solo.** Windows (desde la 1.1.0), macOS y el AppImage. Con el `.deb` o el `.rpm`, instala el archivo nuevo encima del anterior.
- **Requisitos.** Windows 10 u 11 de 64 bits; Linux x86_64 o ARM64 con glibc 2.35 o más reciente y WebKitGTK 4.1 (el AppImage ya trae el suyo); macOS 12 o más reciente. El ejecutable de Windows no tiene firma Authenticode y la app de Mac no está notarizada, así que SmartScreen y Gatekeeper piden una confirmación la primera vez.
