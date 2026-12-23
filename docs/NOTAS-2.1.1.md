# Boladão 2.1.1

[Português](#português) · [English](#english) · [Español](#español)

## Português

Correção para downloads que pareciam travados, principalmente com o processador ocupado.

- **Leitura do link e download.** Os motores rodavam em prioridade baixa e esperavam a vez atrás de qualquer outro programa. Agora eles disputam o processador em igualdade. Só a conversão de vídeo feita pelo processador continua cedendo a vez, e o Modo Jogo segue deixando o jogo na frente.
- **Fim do download.** O item continuava em andamento depois de o arquivo já estar na pasta, até o app terminar de medir volume e forma de onda. Agora ele conclui na hora, e as medidas aparecem na Biblioteca em seguida.
- **Endereço sem resposta.** Quando um endereço do site não respondia, comum em redes com IPv6 ruim, cada conexão esperava 10 segundos antes de tentar o próximo. Agora espera um segundo e meio.

O tema Nostalgia e o resto da versão estão nas [notas da 2.1.0](https://github.com/aekasota/BOLADAO/releases/tag/v2.1.0).

### Qual arquivo baixar

| Sistema | Arquivo |
|---|---|
| Windows 10 e 11 | `Boladao-Instalador.exe` |
| macOS 12 ou mais novo | `Boladao-macos.dmg` |
| Ubuntu, Debian, Mint, Pop!_OS | `Boladao-linux-amd64.deb` · ARM64: `Boladao-linux-arm64.deb` |
| Fedora, openSUSE | `Boladao-linux-x86_64.rpm` · ARM64: `Boladao-linux-aarch64.rpm` |
| Arch e outras distribuições | `Boladao-linux-x86_64.AppImage` · ARM64: `Boladao-linux-aarch64.AppImage` |

Quem já tem o Boladão no Windows, no macOS ou em AppImage não precisa baixar nada: a atualização chega sozinha. Quem usa o `.deb` ou o `.rpm` instala o arquivo novo por cima.

## English

A fix for downloads that looked stuck, mostly with a busy processor.

- **Reading the link and downloading.** The engines ran at low priority and waited behind every other program. They now take their turn like any of them. Only video converted by the processor still gives way, and Game Mode keeps the game first.
- **End of the download.** The item stayed in progress after the file was already in its folder, until the app had measured its loudness and waveform. It now finishes at once, and the measurements reach the Library right after.
- **Addresses that do not answer.** When one of the site's addresses was silent, common on networks with broken IPv6, each connection waited 10 seconds before trying the next one. It now waits a second and a half.

The Nostalgia theme and the rest of the version are in the [2.1.0 notes](https://github.com/aekasota/BOLADAO/releases/tag/v2.1.0).

### Which file to download

| System | File |
|---|---|
| Windows 10 and 11 | `Boladao-Instalador.exe` |
| macOS 12 or newer | `Boladao-macos.dmg` |
| Ubuntu, Debian, Mint, Pop!_OS | `Boladao-linux-amd64.deb` · ARM64: `Boladao-linux-arm64.deb` |
| Fedora, openSUSE | `Boladao-linux-x86_64.rpm` · ARM64: `Boladao-linux-aarch64.rpm` |
| Arch and other distributions | `Boladao-linux-x86_64.AppImage` · ARM64: `Boladao-linux-aarch64.AppImage` |

If you already have Boladão on Windows, macOS or as an AppImage, there is nothing to download: the update arrives by itself. With the `.deb` or `.rpm`, install the new file over the old one.

## Español

Corrección para descargas que parecían bloqueadas, sobre todo con el procesador ocupado.

- **Lectura del enlace y descarga.** Los motores funcionaban con prioridad baja y esperaban detrás de cualquier otro programa. Ahora compiten por el procesador en igualdad. Solo la conversión de vídeo hecha por el procesador sigue cediendo el turno, y el Modo Juego mantiene el juego primero.
- **Fin de la descarga.** El elemento seguía en curso con el archivo ya en su carpeta, hasta que la app terminaba de medir el volumen y la forma de onda. Ahora termina al momento, y las medidas llegan a la Biblioteca enseguida.
- **Direcciones sin respuesta.** Cuando una dirección del sitio no respondía, algo común en redes con IPv6 defectuoso, cada conexión esperaba 10 segundos antes de probar la siguiente. Ahora espera un segundo y medio.

El tema Nostalgia y el resto de la versión están en las [notas de la 2.1.0](https://github.com/aekasota/BOLADAO/releases/tag/v2.1.0).

### Qué archivo descargar

| Sistema | Archivo |
|---|---|
| Windows 10 y 11 | `Boladao-Instalador.exe` |
| macOS 12 o más nuevo | `Boladao-macos.dmg` |
| Ubuntu, Debian, Mint, Pop!_OS | `Boladao-linux-amd64.deb` · ARM64: `Boladao-linux-arm64.deb` |
| Fedora, openSUSE | `Boladao-linux-x86_64.rpm` · ARM64: `Boladao-linux-aarch64.rpm` |
| Arch y otras distribuciones | `Boladao-linux-x86_64.AppImage` · ARM64: `Boladao-linux-aarch64.AppImage` |

Si ya tienes Boladão en Windows, macOS o AppImage, no hay nada que descargar: la actualización llega sola. Con el `.deb` o el `.rpm`, instala el archivo nuevo encima.
