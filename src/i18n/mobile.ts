// Shared by the desktop and the standalone phone bundle. No IPC dependencies.
// Spanish follows the neutral glossary: "teléfono", "equipo", "video".
// The texts of the desktop Phones panel live in src/app/phone/text.ts.
const copy = {
  // Desktop: "Download to" and the share buttons (Download, Queue, Library).
  destination: ["Baixar em", "Download to", "Descargar en"],
  local: ["Computador", "Computer", "Equipo"],
  phone: ["Celular", "Phone", "Teléfono"],
  keep: ["Manter uma cópia no computador", "Keep a copy on the computer", "Guardar una copia en el equipo"],
  offline: [
    "Celular desconectado. Confira o destino.",
    "Phone disconnected. Check the destination.",
    "Teléfono desconectado. Revisa el destino.",
  ],
  awayHint: [
    "Abra a página no celular para receber os arquivos.",
    "Open the page on your phone to receive the files.",
    "Abre la página en el teléfono para recibir los archivos.",
  ],
  temp: ["Fica disponível por 24 h.", "Available for 24 h.", "Disponible durante 24 h."],
  // iPhone and iPad only: Safari never saves to Photos by itself.
  savedToFiles: [
    "O Safari salva no app Arquivos, em Downloads. Para levar um vídeo ao app Fotos, abra-o e toque em Compartilhar → Salvar Vídeo.",
    "Safari saves to the Files app, in Downloads. To add a video to Photos, open it and tap Share → Save Video.",
    "Safari guarda en la app Archivos, en Descargas. Para llevar un video a Fotos, ábrelo y toca Compartir → Guardar video.",
  ],
  seeReceived: ["Ver em Recebidos", "See in Received", "Ver en Recibidos"],
  savePC: ["Salvar no computador", "Save to computer", "Guardar en el equipo"],
  send: ["Enviar ao celular", "Send to phone", "Enviar al teléfono"],
  sent: ["Disponível no celular", "Available on the phone", "Disponible en el teléfono"],
  exists: [
    "Confira a pasta e os arquivos existentes.",
    "Check the folder and the existing files.",
    "Revisa la carpeta y los archivos existentes.",
  ],
  missing: ["Arquivo indisponível.", "File unavailable.", "Archivo no disponible."],

  // Page: pairing and connection.
  title: ["Conectar celular", "Connect phone", "Conectar teléfono"],
  enter: [
    "Digite o código que aparece no Boladão do computador.",
    "Enter the code shown in Boladão on the computer.",
    "Escribe el código que aparece en Boladão en el equipo.",
  ],
  pin: ["Código de acesso", "Access code", "Código de acceso"],
  connect: ["Conectar", "Connect", "Conectar"],
  online: ["Conectado", "Connected", "Conectado"],
  reconnect: ["Reconectando…", "Reconnecting…", "Reconectando…"],
  disconnect: ["Desconectar", "Disconnect", "Desconectar"],
  // The connection chip asks once before ending the connection.
  disconnectConfirm: ["Toque para sair", "Tap to leave", "Toca para salir"],
  closed: [
    "Conexão encerrada. Escaneie o novo QR Code.",
    "Connection closed. Scan the new QR code.",
    "Conexión cerrada. Escanea el nuevo código QR.",
  ],

  // Page: download.
  link: ["Cole um link aqui", "Paste a link here", "Pega un enlace aquí"],
  clear: ["Limpar", "Clear", "Borrar"],
  probe: ["Buscando informações…", "Fetching details…", "Buscando información…"],
  video: ["Vídeo", "Video", "Video"],
  audio: ["Áudio", "Audio", "Audio"],
  best: ["Melhor disponível", "Best available", "Mejor disponible"],
  format: ["Formato", "Format", "Formato"],
  compatibility: [
    "Pode precisar de outro player no celular.",
    "You may need another player on your phone.",
    "Puede que necesites otro reproductor en el teléfono.",
  ],
  download: ["Baixar", "Download", "Descargar"],

  // Page: received files and jobs.
  received: ["Recebidos", "Received", "Recibidos"],
  empty: [
    "Os arquivos enviados pelo computador aparecem aqui.",
    "Files from the computer appear here.",
    "Aquí aparecen los archivos enviados desde el equipo.",
  ],
  save: ["Salvar no celular", "Save to phone", "Guardar en el teléfono"],
  ready: ["Pronto para baixar", "Ready to download", "Listo para descargar"],
  downloading: ["Baixando no computador", "Downloading on the computer", "Descargando en el equipo"],
  processing: ["Preparando o arquivo", "Preparing the file", "Preparando el archivo"],
  paused: ["Pausado", "Paused", "En pausa"],
  queued: ["Na fila", "Queued", "En cola"],
  failed: [
    "O download falhou. Confira a Fila no computador.",
    "The download failed. Check the Queue on the computer.",
    "La descarga falló. Revisa la Cola en el equipo.",
  ],
  disk: [
    "Falta espaço no computador. Libere espaço e tente de novo.",
    "The computer is out of space. Free up space and try again.",
    "Falta espacio en el equipo. Libera espacio y vuelve a intentarlo.",
  ],
  gpuFailed: [
    "A GPU do computador falhou ao converter este arquivo.",
    "The computer's GPU failed to convert this file.",
    "La GPU del equipo falló al convertir este archivo.",
  ],
  proxyUnavailable: [
    "A conexão protegida para pedidos do celular não abriu. Reabra o Boladão no computador e tente de novo.",
    "The protected connection for phone requests didn't open. Reopen Boladão on the computer and try again.",
    "La conexión protegida para solicitudes del teléfono no se abrió. Vuelve a abrir Boladão en el equipo e inténtalo de nuevo.",
  ],
  pause: ["Pausar", "Pause", "Pausar"],
  resume: ["Retomar", "Resume", "Reanudar"],
  cancel: ["Cancelar", "Cancel", "Cancelar"],
  transferring: ["Enviando arquivo", "Sending file", "Enviando archivo"],
  // A download request nobody decided on the computer.
  requestTitle: ["Pedido de download", "Download request", "Solicitud de descarga"],
  expired: ["Expirou", "Expired", "Caducó"],
  expiredRequests: ["Pedidos expirados", "Expired requests", "Solicitudes caducadas"],
  declinedRequests: ["Pedidos recusados", "Declined requests", "Solicitudes rechazadas"],

  // Page: messages.
  messages: ["Mensagens", "Messages", "Mensajes"],
  messageTo: ["Mensagem para o computador", "Message the computer", "Mensaje para el equipo"],
  messageHint: ["Mensagem", "Message", "Mensaje"],
  noMessages: [
    "As mensagens desta conexão aparecem aqui.",
    "Messages from this connection appear here.",
    "Aquí aparecen los mensajes de esta conexión.",
  ],
  sendText: ["Enviar", "Send", "Enviar"],
  copy: ["Copiar", "Copy", "Copiar"],
  copied: ["Copiado", "Copied", "Copiado"],
  copyLink: ["Copiar link", "Copy link", "Copiar enlace"],
  // The browser refused the copy: the bubble's text can still be selected.
  copyHold: ["Segure o texto para copiar", "Hold the text to copy", "Mantén pulsado el texto para copiar"],
  useInDownload: ["Usar em Baixar", "Use in Download", "Usar en Descargar"],
  notSent: ["Não enviado.", "Not sent.", "No enviado."],

  // Server error codes. Each text names the problem and the way out.
  pairingInvalid: [
    "Código errado ou vencido. Confira o código na tela do computador.",
    "Wrong or expired code. Check the code on the computer screen.",
    "Código incorrecto o caducado. Revisa el código en la pantalla del equipo.",
  ],
  pairingWait: [
    "Muitas tentativas. Aguarde alguns segundos e tente de novo.",
    "Too many attempts. Wait a few seconds and try again.",
    "Demasiados intentos. Espera unos segundos y vuelve a intentarlo.",
  ],
  pairingLocked: [
    "O código foi bloqueado por excesso de tentativas. Gere um código novo no computador.",
    "The code was blocked after too many attempts. Create a new code on the computer.",
    "El código se bloqueó por demasiados intentos. Genera un código nuevo en el equipo.",
  ],
  sessionExpired: [
    "A conexão expirou. Conecte de novo pelo QR Code ou pelo código do computador.",
    "The connection expired. Connect again with the QR code or the code on the computer.",
    "La conexión caducó. Vuelve a conectar con el código QR o el código del equipo.",
  ],
  // device_taken: the computer already has as many phones as it accepts. No number,
  // so the text never depends on the limit, and nothing about the other phones.
  taken: [
    "Este computador chegou ao limite de celulares conectados. Desconecte um celular no Boladão do computador e tente de novo.",
    "This computer reached its limit of connected phones. Disconnect a phone in Boladão on the computer and try again.",
    "Este equipo llegó al límite de teléfonos conectados. Desconecta un teléfono en Boladão en el equipo y vuelve a intentarlo.",
  ],
  analysisExpired: [
    "A análise do link expirou. Analise de novo para continuar; suas escolhas continuam.",
    "The link analysis expired. Analyze it again to continue; your choices stay.",
    "El análisis del enlace caducó. Analízalo de nuevo para continuar; tus elecciones se mantienen.",
  ],
  artworkExpired: [
    "A capa expirou. Escolha a imagem de novo.",
    "The cover expired. Choose the image again.",
    "La portada caducó. Elige la imagen de nuevo.",
  ],
  artworkLimit: [
    "Use uma imagem JPEG ou PNG de até 20 MB. Cada conexão aceita até 12 capas.",
    "Use a JPEG or PNG image up to 20 MB. Each connection accepts up to 12 covers.",
    "Usa una imagen JPEG o PNG de hasta 20 MB. Cada conexión acepta hasta 12 portadas.",
  ],
  receiptConflict: [
    "O computador mudou este pedido. Confira os itens e envie de novo.",
    "The computer changed this request. Review the items and send again.",
    "El equipo cambió esta solicitud. Revisa los elementos y envíala de nuevo.",
  ],
  alreadyReceived: ["Já estava no computador.", "Already on the computer.", "Ya estaba en el equipo."],
  uploadLost: [
    "A transferência foi interrompida no computador. Tente de novo; o envio recomeça deste arquivo.",
    "The transfer was interrupted on the computer. Try again; the upload restarts from this file.",
    "La transferencia se interrumpió en el equipo. Vuelve a intentarlo; el envío se reanuda desde este archivo.",
  ],
  uploadMismatch: [
    "Este arquivo é diferente do que começou a ser enviado. Escolha o arquivo original.",
    "This file is different from the one being uploaded. Choose the original file.",
    "Este archivo es distinto del que se empezó a enviar. Elige el archivo original.",
  ],
  storageFull: [
    "Falta espaço no computador. Libere espaço ou troque a pasta de recebidos no computador.",
    "The computer is out of space. Free up space or change the received files folder on the computer.",
    "Falta espacio en el equipo. Libera espacio o cambia la carpeta de recibidos en el equipo.",
  ],
  folderDenied: [
    "O computador não conseguiu gravar na pasta de destino. Peça para escolher outra.",
    "The computer couldn't write to the destination folder. Ask to pick another one.",
    "El equipo no pudo guardar en la carpeta de destino. Pide elegir otra.",
  ],
  quota: [
    "Esta conexão chegou ao limite de envios e pedidos. Aumente o limite em Ajustes → Celular, no computador, ou conecte de novo.",
    "This connection reached its upload and request limit. Raise it in Settings → Phone on the computer, or connect again.",
    "Esta conexión llegó al límite de envíos y solicitudes. Súbelo en Ajustes → Teléfono en el equipo o vuelve a conectar.",
  ],
  unsupported: [
    "Este link não é de um vídeo ou áudio público de uma plataforma compatível.",
    "This link isn't a public video or audio from a supported platform.",
    "Este enlace no es de un video o audio público de una plataforma compatible.",
  ],
  drm: [
    "Este conteúdo tem proteção contra cópia (DRM) e não pode ser baixado.",
    "This content is copy-protected (DRM) and can't be downloaded.",
    "Este contenido tiene protección anticopia (DRM) y no se puede descargar.",
  ],
  providerLogin: [
    "A plataforma pediu login. Envie o link para o computador revisar; ele pode usar as contas conectadas lá.",
    "The platform asked for sign-in. Send the link to the computer for review; it can use the accounts connected there.",
    "La plataforma pidió iniciar sesión. Envía el enlace al equipo para revisarlo; puede usar las cuentas conectadas allí.",
  ],
  providerBusy: [
    "A plataforma limitou os pedidos. Tente de novo em alguns minutos.",
    "The platform is limiting requests. Try again in a few minutes.",
    "La plataforma está limitando las solicitudes. Vuelve a intentarlo en unos minutos.",
  ],
  failedProbe: [
    "Não foi possível abrir o link. Confira se ele é público e está completo.",
    "Couldn't open the link. Check that it's public and complete.",
    "No se pudo abrir el enlace. Comprueba que sea público y esté completo.",
  ],
  busyRetrying: [
    "O computador está ocupado. Tentando de novo…",
    "The computer is busy. Retrying…",
    "El equipo está ocupado. Reintentando…",
  ],
  busy: [
    "O computador está ocupado. Tente de novo em instantes.",
    "The computer is busy. Try again in a moment.",
    "El equipo está ocupado. Vuelve a intentarlo en un momento.",
  ],
  gameMode: [
    "O computador está em Modo Jogo. O envio continua sozinho quando o jogo fechar.",
    "The computer is in Game Mode. The upload resumes on its own when the game closes.",
    "El equipo está en Modo Juego. El envío continúa solo cuando se cierre el juego.",
  ],
  badRequest: [
    "O computador não aceitou este pedido. Recarregue a página e tente de novo.",
    "The computer didn't accept this request. Reload the page and try again.",
    "El equipo no aceptó esta solicitud. Recarga la página y vuelve a intentarlo.",
  ],
  noResponse: [
    "Sem resposta do computador. Confira o Wi-Fi e se o Boladão continua aberto.",
    "No response from the computer. Check the Wi-Fi and that Boladão is still open.",
    "Sin respuesta del equipo. Revisa el wifi y que Boladão siga abierto.",
  ],
  crashed: [
    "A página parou de responder. Recarregue: a conexão e os downloads continuam no computador.",
    "The page stopped working. Reload it: the connection and the downloads continue on the computer.",
    "La página dejó de funcionar. Recárgala: la conexión y las descargas siguen en el equipo.",
  ],
  error: [
    "Não foi possível concluir. Tente de novo.",
    "Couldn't finish. Try again.",
    "No se pudo completar. Vuelve a intentarlo.",
  ],

  // Error actions: the button that fixes the error.
  retry: ["Tentar de novo", "Try again", "Reintentar"],
  connectAgain: ["Conectar de novo", "Connect again", "Volver a conectar"],
  analyzeAgain: ["Analisar de novo", "Analyze again", "Analizar de nuevo"],
  chooseImage: ["Escolher imagem", "Choose image", "Elegir imagen"],
  chooseOtherImage: ["Escolher outra imagem", "Choose another image", "Elegir otra imagen"],
  refreshView: ["Atualizar", "Refresh", "Actualizar"],
  chooseFile: ["Escolher arquivo", "Choose file", "Elegir archivo"],
  pasteOther: ["Colar outro link", "Paste another link", "Pegar otro enlace"],
  sendReview: [
    "Enviar para revisar no computador",
    "Send for review on the computer",
    "Enviar para revisar en el equipo",
  ],
  cancelUpload: ["Cancelar envio", "Cancel upload", "Cancelar envío"],
  reload: ["Recarregar", "Reload", "Recargar"],
} as const;
export type MobileText = keyof typeof copy;
export function mobileText(lang: string) {
  return (key: MobileText): string => copy[key][lang === "en" ? 1 : lang === "es" ? 2 : 0];
}
