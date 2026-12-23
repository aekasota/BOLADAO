// Texts of the desktop Phones panel, in PT-BR, EN and ES.
// `{name}`-style slots are filled by `phoneText`; a pair of rows is [singular, plural].
type Row = readonly [string, string, string];
const copy = {
  title: ["Celulares", "Phones", "Teléfonos"],
  qr: ["QR Code", "QR code", "Código QR"],
  online: ["Conectado", "Connected", "Conectado"],
  away: ["Ausente", "Away", "Ausente"],
  offline: ["Desconectado", "Disconnected", "Desconectado"],
  // Beside the name in the List, while this phone has a transfer of its own.
  sendingNow: ["Enviando", "Sending", "Enviando"],
  receivingNow: ["Recebendo", "Receiving", "Recibiendo"],
  awayHeader: ["Ausente · abra a página no celular", "Away · open the page on your phone", "Ausente · abre la página en el teléfono"],
  connClosed: ["Conexão fechada", "Connection closed", "Conexión cerrada"],
  connWaiting: ["Aguardando celular", "Waiting for a phone", "Esperando un teléfono"],
  connOpen: ["Conexão aberta", "Connection open", "Conexión abierta"],
  start: ["Abrir conexão", "Open connection", "Abrir conexión"],
  // Drops every phone; "Desconectar", in the conversation, drops only that one.
  stopShort: ["Encerrar conexão", "Close connection", "Cerrar conexión"],
  stopHint: ["Desconecta todos os celulares", "Disconnects every phone", "Desconecta todos los teléfonos"],
  changeNetwork: ["Trocar de rede", "Change network", "Cambiar de red"],
  emptyTitle: ["Conecte um celular", "Connect a phone", "Conecta un teléfono"],
  emptyBody: [
    "Troque arquivos, textos e links com o celular pela rede local.",
    "Share files, text and links with your phone over the local network.",
    "Comparte archivos, textos y enlaces con el teléfono por la red local.",
  ],
  trust: [
    "Use uma rede de confiança. A conexão local usa HTTP sem criptografia.",
    "Use a trusted network. The local connection uses unencrypted HTTP.",
    "Usa una red de confianza. La conexión local usa HTTP sin cifrar.",
  ],
  scan: [
    "Aponte a câmera do celular para o QR Code.",
    "Point your phone's camera at the QR code.",
    "Apunta la cámara del teléfono al código QR.",
  ],
  manual: ["Ou abra no navegador", "Or open in a browser", "O abre en el navegador"],
  copyAddress: ["Copiar endereço", "Copy address", "Copiar dirección"],
  copied: ["Copiado", "Copied", "Copiado"],
  pin: ["Código de acesso", "Access code", "Código de acceso"],
  refresh: ["Gerar outro código", "New code", "Generar otro código"],
  inviteNote: [
    "O código muda a cada 2 minutos e vale para um celular.",
    "The code changes every 2 minutes and works for one phone.",
    "El código cambia cada 2 minutos y sirve para un teléfono.",
  ],
  help: ["Não conseguiu conectar?", "Can't connect?", "¿No puedes conectar?"],
  hint: [
    "Confira se os dois aparelhos estão na mesma rede e se o firewall do computador permite o Boladão em redes privadas. Redes de convidados costumam bloquear a conexão.",
    "Check that both devices are on the same network and that the computer's firewall allows Boladão on private networks. Guest networks often block the connection.",
    "Comprueba que ambos dispositivos estén en la misma red y que el firewall del equipo permita Boladão en redes privadas. Las redes de invitados suelen bloquear la conexión.",
  ],
  locked: [
    "Muitas tentativas com código errado. Gere um novo código para continuar.",
    "Too many wrong codes. Generate a new code to continue.",
    "Demasiados códigos incorrectos. Genera un código nuevo para continuar.",
  ],
  // Another phone while others stay connected (C9).
  connectAnother: ["Conectar outro celular", "Connect another phone", "Conectar otro teléfono"],
  phoneLimit: ["Limite de {n} celulares conectados", "Limit of {n} connected phones", "Límite de {n} teléfonos conectados"],
  connectedOf: ["{n} de {limit} conectados", "{n} of {limit} connected", "{n} de {limit} conectados"],
  limitOffline: [
    "Limite de {n} celulares conectados. Desconecte um para conectar este.",
    "Limit of {n} connected phones. Disconnect one to connect this one.",
    "Límite de {n} teléfonos conectados. Desconecta uno para conectar este.",
  ],
  listHint: [
    "As conversas aparecem aqui quando um celular se conecta.",
    "Conversations appear here once a phone connects.",
    "Las conversaciones aparecen aquí cuando se conecta un teléfono.",
  ],
  you: ["Você: ", "You: ", "Tú: "],
  unreadOne: ["{n} não lida", "{n} unread", "{n} sin leer"],
  unreadMany: ["{n} não lidas", "{n} unread", "{n} sin leer"],
  back: ["Voltar às conversas", "Back to conversations", "Volver a las conversaciones"],
  more: ["Mais opções", "More options", "Más opciones"],
  close: ["Fechar", "Close", "Cerrar"],
  expand: ["Ampliar", "Expand", "Ampliar"],
  shrink: ["Reduzir", "Shrink", "Reducir"],
  rename: ["Renomear", "Rename", "Cambiar nombre"],
  renameAria: ["Nome do celular", "Phone name", "Nombre del teléfono"],
  renameFailed: ["Não foi possível renomear.", "Couldn't rename.", "No se pudo cambiar el nombre."],
  disconnect: ["Desconectar", "Disconnect", "Desconectar"],
  forget: ["Esquecer este celular", "Forget this phone", "Olvidar este teléfono"],
  forgetOnline: ["Desconectar e esquecer", "Disconnect and forget", "Desconectar y olvidar"],
  forgetTitle: ["Esquecer {name}?", "Forget {name}?", "¿Olvidar {name}?"],
  forgetBody: [
    "Apaga o histórico desta conversa neste computador. Os arquivos salvos continuam nas pastas.",
    "Deletes this conversation's history on this computer. Saved files stay in their folders.",
    "Borra el historial de esta conversación en este equipo. Los archivos guardados siguen en sus carpetas.",
  ],
  forgetBodyOnline: [" O celular será desconectado.", " The phone will be disconnected.", " El teléfono se desconectará."],
  forgetConfirm: ["Esquecer", "Forget", "Olvidar"],
  forgetFailed: [
    "Não foi possível esquecer. Tente de novo.",
    "Couldn't forget this phone. Try again.",
    "No se pudo olvidar el teléfono. Vuelve a intentarlo.",
  ],
  cancel: ["Cancelar", "Cancel", "Cancelar"],
  interruptOne: ["Interromper {n} transferência?", "Stop {n} transfer?", "¿Interrumpir {n} transferencia?"],
  interruptMany: ["Interromper {n} transferências?", "Stop {n} transfers?", "¿Interrumpir {n} transferencias?"],
  interruptBody: [
    "O que já chegou fica salvo. O restante precisa ser enviado de novo.",
    "What already arrived stays saved. The rest must be sent again.",
    "Lo que ya llegó queda guardado. El resto debe enviarse de nuevo.",
  ],
  interruptConfirm: ["Interromper", "Stop", "Interrumpir"],
  goBack: ["Voltar", "Go back", "Volver"],
  today: ["Hoje", "Today", "Hoy"],
  yesterday: ["Ontem", "Yesterday", "Ayer"],
  unreadDivider: ["Não lidas", "Unread", "Sin leer"],
  loadingOlder: ["Carregando mensagens anteriores", "Loading earlier messages", "Cargando mensajes anteriores"],
  olderFailed: [
    "Não foi possível carregar as mensagens anteriores.",
    "Couldn't load earlier messages.",
    "No se pudieron cargar los mensajes anteriores.",
  ],
  historyReadOnly: [
    "As conversas desta sessão não serão salvas.",
    "This session's conversations won't be saved.",
    "Las conversaciones de esta sesión no se guardarán.",
  ],
  listFailed: ["Não foi possível carregar as conversas.", "Couldn't load conversations.", "No se pudieron cargar las conversaciones."],
  openFailed: ["Não foi possível abrir esta conversa.", "Couldn't open this conversation.", "No se pudo abrir esta conversación."],
  retry: ["Tentar de novo", "Try again", "Reintentar"],
  emptyConversation: ["Nenhuma mensagem ainda.", "No messages yet.", "Aún no hay mensajes."],
  emptyConversationOnline: [
    "Envie um texto ou um arquivo para {name}.",
    "Send {name} a text or a file.",
    "Envía un texto o un archivo a {name}.",
  ],
  jumpLatest: ["Ir para a mais recente", "Jump to latest", "Ir al más reciente"],
  copy: ["Copiar", "Copy", "Copiar"],
  useInDownload: ["Usar em Baixar", "Use in Download", "Usar en Descargar"],
  copyLink: ["Copiar link", "Copy link", "Copiar enlace"],
  notSent: ["Não enviado.", "Not sent.", "No enviado."],
  announceText: ["Nova mensagem de {name}", "New message from {name}", "Nuevo mensaje de {name}"],
  announceFile: ["{name} quer enviar {n} arquivo", "{name} wants to send {n} file", "{name} quiere enviar {n} archivo"],
  announceFiles: ["{name} quer enviar {n} arquivos", "{name} wants to send {n} files", "{name} quiere enviar {n} archivos"],
  placeholder: ["Mensagem para {name}", "Message {name}", "Mensaje para {name}"],
  attach: ["Enviar arquivos", "Send files", "Enviar archivos"],
  send: ["Enviar", "Send", "Enviar"],
  offlineNotice: [
    "Desconectado. Conecte este celular para enviar.",
    "Disconnected. Connect this phone to send.",
    "Desconectado. Conecta este teléfono para enviar.",
  ],
  connect: ["Conectar", "Connect", "Conectar"],
  autoStrip: [
    "Envios aceitos sem perguntar · {used} de {quota}",
    "Accepting uploads without asking · {used} of {quota}",
    "Aceptando envíos sin preguntar · {used} de {quota}",
  ],
  askAgain: ["Voltar a perguntar", "Ask every time", "Preguntar siempre"],
  shareTitleOne: ["{n} arquivo · {size}", "{n} file · {size}", "{n} archivo · {size}"],
  shareTitleMany: ["{n} arquivos · {size}", "{n} files · {size}", "{n} archivos · {size}"],
  shareSend: ["Enviar ao celular", "Send to phone", "Enviar al teléfono"],
  shareRemove: ["Retirar {name}", "Remove {name}", "Quitar {name}"],
  shareTooMany: ["Envie até 100 arquivos por vez.", "Send up to 100 files at a time.", "Envía hasta 100 archivos a la vez."],
  shareFailed: ["Confira os arquivos e a conexão.", "Check the files and the connection.", "Revisa los archivos y la conexión."],
  shareUnavailable: ["Indisponível", "Unavailable", "No disponible"],
  openInWorkshop: ["Abrir na Oficina", "Open in the Workshop", "Abrir en el Taller"],
  preparing: ["Preparando…", "Preparing…", "Preparando…"],
  sending: ["Enviando · {pct} · {speed}", "Sending · {pct} · {speed}", "Enviando · {pct} · {speed}"],
  available: ["Disponível no celular", "Available on the phone", "Disponible en el teléfono"],
  available24: ["Fica disponível por 24 h.", "Available for 24 h.", "Disponible durante 24 h."],
  expired: ["Expirou", "Expired", "Caducó"],
  canceled: ["Cancelado", "Canceled", "Cancelado"],
  sendFailed: ["Não foi enviado.", "Not sent.", "No se envió."],
  queuedPC: ["Na fila do computador", "In the computer's queue", "En la cola del equipo"],
  downloadingPC: ["Baixando no computador · {pct}", "Downloading on the computer · {pct}", "Descargando en el equipo · {pct}"],
  processingPC: ["Preparando o arquivo", "Preparing the file", "Preparando el archivo"],
  downloadFailed: ["O download falhou.", "The download failed.", "La descarga falló."],
  viewQueue: ["Ver na Fila", "View in the Queue", "Ver en la Cola"],
  requestTitle: ["Pedido de download · {n}", "Download request · {n}", "Solicitud de descarga · {n}"],
  followTitle: ["Acompanhar no computador", "Follow on this computer", "Seguir en este equipo"],
  followDetail: [
    "A cada hora · as novidades ficam para revisão · usa os ajustes deste computador",
    "Hourly · new items wait for review · uses this computer's settings",
    "Cada hora · las novedades esperan revisión · usa los ajustes de este equipo",
  ],
  destComputer: ["Computador", "Computer", "Equipo"],
  destPhone: ["Celular", "Phone", "Teléfono"],
  destBoth: ["Celular e computador", "Phone and computer", "Teléfono y equipo"],
  priority: ["Prioridade", "Priority", "Prioridad"],
  scheduled: ["Agendado para {when}", "Scheduled for {when}", "Programado para el {when}"],
  unknownDuration: [
    "Duração desconhecida. Acompanhe o espaço livre.",
    "Unknown duration. Keep an eye on free space.",
    "Duración desconocida. Vigila el espacio libre.",
  ],
  duplicates: ["Já existem · {n}", "Already downloaded · {n}", "Ya descargados · {n}"],
  duplicatesLabel: ["Já existem", "Already downloaded", "Ya descargados"],
  duplicatesHint: [
    "Marque só o que deseja baixar de novo.",
    "Select only what you want to download again.",
    "Marca solo lo que quieras volver a descargar.",
  ],
  acceptCount: ["Aceitar · {n}", "Accept · {n}", "Aceptar · {n}"],
  queued: ["Na fila", "Queued", "En cola"],
  downloading: ["Baixando · {pct}", "Downloading · {pct}", "Descargando · {pct}"],
  done: ["Concluído", "Done", "Completado"],
  failed: ["Falhou", "Failed", "Falló"],
  declined: ["Recusado", "Declined", "Rechazado"],
  linkTitle: ["Link para revisar", "Link to review", "Enlace para revisar"],
  linkBody: [
    "A consulta pode usar as contas deste computador. Confira o destino antes de baixar.",
    "The lookup may use this computer's accounts. Check the destination before downloading.",
    "La consulta puede usar las cuentas de este equipo. Revisa el destino antes de descargar.",
  ],
  openInDownload: ["Abrir em Baixar", "Open in Download", "Abrir en Descargar"],
  openedInDownload: ["Aberto em Baixar", "Opened in Download", "Abierto en Descargar"],
  linkExpired: ["O link expirou. Peça para enviar de novo.", "The link expired. Ask for it to be sent again.", "El enlace caducó. Pide que lo envíen de nuevo."],
  networkDown: [
    "Rede local indisponível. Confira o Wi-Fi ou o cabo do computador.",
    "Local network unavailable. Check the computer's Wi-Fi or cable.",
    "Red local no disponible. Revisa el wifi o el cable del equipo.",
  ],
  desktopOnly: ["Disponível no aplicativo para computador.", "Available in the desktop app.", "Disponible en la aplicación de escritorio."],
  // Receiving
  wantsSendOne: ["Quer enviar {n} arquivo", "Wants to send {n} file", "Quiere enviar {n} archivo"],
  wantsSendMany: ["Quer enviar {n} arquivos", "Wants to send {n} files", "Quiere enviar {n} archivos"],
  wantsConvertOne: ["Quer converter {n} arquivo", "Wants to convert {n} file", "Quiere convertir {n} archivo"],
  wantsConvertMany: ["Quer converter {n} arquivos", "Wants to convert {n} files", "Quiere convertir {n} archivos"],
  convertDetail: ["Converter e devolver", "Convert and send back", "Convertir y devolver"],
  upTo: ["até {size}", "up to {size}", "hasta {size}"],
  cuts: ["trechos {ranges}", "clips {ranges}", "cortes {ranges}"],
  viewFiles: ["Ver arquivos ({n})", "View files ({n})", "Ver archivos ({n})"],
  viewFilesLabel: ["Ver arquivos", "View files", "Ver archivos"],
  remove: ["Retirar", "Remove", "Quitar"],
  accept: ["Aceitar", "Accept", "Aceptar"],
  decline: ["Recusar", "Decline", "Rechazar"],
  saveIn: ["Salvar em {folder}", "Save to {folder}", "Guardar en {folder}"],
  changeDestination: ["Alterar destino", "Change destination", "Cambiar destino"],
  setDefault: ["Usar como padrão", "Set as default", "Usar como predeterminado"],
  useDefault: ["Usar padrão", "Use default", "Usar predeterminado"],
  options: ["Opções de recebimento", "Receiving options", "Opciones de recepción"],
  autoToggle: [
    "Aceitar próximos envios deste celular até desconectar",
    "Accept further uploads from this phone until it disconnects",
    "Aceptar los próximos envíos de este teléfono hasta desconectar",
  ],
  autoDetail: [
    "Até {quota} nesta conexão. Conversões continuam pedindo aprovação.",
    "Up to {quota} in this connection. Conversions still ask for approval.",
    "Hasta {quota} en esta conexión. Las conversiones siguen pidiendo aprobación.",
  ],
  keepCopy: ["Guardar cópia no computador", "Keep a copy on this computer", "Guardar una copia en el equipo"],
  whisper: [
    "Baixar o modelo de transcrição (148 MB)",
    "Download the transcription model (148 MB)",
    "Descargar el modelo de transcripción (148 MB)",
  ],
  whisperUnavailable: [
    "Transcrição indisponível neste computador.",
    "Transcription isn't available on this computer.",
    "La transcripción no está disponible en este equipo.",
  ],
  verifying: ["Verificando destino…", "Checking destination…", "Comprobando destino…"],
  receiving: ["Recebendo {i} de {n}", "Receiving {i} of {n}", "Recibiendo {i} de {n}"],
  waitingPhone: ["Aguardando o celular voltar", "Waiting for the phone to come back", "Esperando a que vuelva el teléfono"],
  publishing: ["Verificando arquivo…", "Checking file…", "Comprobando archivo…"],
  converting: ["Convertendo…", "Converting…", "Convirtiendo…"],
  received: ["Recebido", "Received", "Recibido"],
  receivedOne: ["Recebido · {n} arquivo · {size}", "Received · {n} file · {size}", "Recibido · {n} archivo · {size}"],
  receivedMany: ["Recebido · {n} arquivos · {size}", "Received · {n} files · {size}", "Recibido · {n} archivos · {size}"],
  partial: ["{a} recebidos · {b} com falha", "{a} received · {b} failed", "{a} recibidos · {b} con error"],
  partialHint: [
    "Peça para enviar de novo o que falhou.",
    "Ask for the failed files to be sent again.",
    "Pide que envíen de nuevo lo que falló.",
  ],
  returned: [
    "Resultados prontos e devolvidos ao celular",
    "Results ready and sent back to the phone",
    "Resultados listos y devueltos al teléfono",
  ],
  receiveFailed: ["Não foi possível receber", "Couldn't receive", "No se pudo recibir"],
  showInFolder: ["Mostrar na pasta", "Show in folder", "Mostrar en la carpeta"],
  folderRecreated: [
    "A pasta de recebidos foi recriada em {path}.",
    "The received files folder was recreated at {path}.",
    "La carpeta de recibidos se volvió a crear en {path}.",
  ],
  chooseFolder: ["Escolha uma pasta", "Choose a folder", "Elige una carpeta"],
  // Settings → Phone → Received files (ReceivedSection)
  folderLabel: ["Pasta de destino", "Destination folder", "Carpeta de destino"],
  restoreDefault: ["Restaurar padrão", "Restore default", "Restaurar predeterminado"],
  folderPrivacy: [
    "Só este computador vê o caminho. O celular vê apenas “Recebidos no computador”.",
    "Only this computer sees the path. The phone only sees “Received on the computer”.",
    "Solo este equipo ve la ruta. El teléfono solo ve “Recibidos en el equipo”.",
  ],
  folderSaveFailed: [
    "Não foi possível salvar a pasta. Escolha outra.",
    "Couldn't save the folder. Choose another one.",
    "No se pudo guardar la carpeta. Elige otra.",
  ],
  // Desktop errors of exchange_action
  storage_full: [
    "Sem espaço nessa unidade. Escolha outra pasta.",
    "Not enough space on this drive. Choose another folder.",
    "No hay espacio en esta unidad. Elige otra carpeta.",
  ],
  folder_denied: [
    "Sem permissão para gravar nessa pasta. Escolha outra.",
    "No permission to write to this folder. Choose another one.",
    "Sin permiso para escribir en esta carpeta. Elige otra.",
  ],
  folder_missing: [
    "A pasta não está disponível. Escolha outra.",
    "This folder isn't available. Choose another one.",
    "La carpeta no está disponible. Elige otra.",
  ],
  quota: [
    "Limite desta conexão atingido. Ajuste em Ajustes → Celular.",
    "This connection's limit was reached. Adjust it in Settings → Phone.",
    "Se alcanzó el límite de esta conexión. Ajústalo en Ajustes → Teléfono.",
  ],
  receipt_conflict: [
    "O pedido mudou no celular. Confira os arquivos.",
    "The request changed on the phone. Review the files.",
    "La solicitud cambió en el teléfono. Revisa los archivos.",
  ],
  upload_lost: [
    "A transferência foi interrompida. O celular pode tentar de novo.",
    "The transfer was interrupted. The phone can try again.",
    "La transferencia se interrumpió. El teléfono puede volver a intentarlo.",
  ],
  revealMissing: [
    "A pasta deste arquivo não está disponível. Ela pode ter sido movida ou apagada.",
    "This file's folder isn't available. It may have been moved or deleted.",
    "La carpeta de este archivo no está disponible. Puede que se haya movido o eliminado.",
  ],
  unmarked: [
    "Este arquivo não pôde ser marcado como baixado da internet.",
    "This file couldn't be marked as downloaded from the internet.",
    "Este archivo no se pudo marcar como descargado de internet.",
  ],
  conversationGone: ["A conversa não existe mais.", "This conversation no longer exists.", "La conversación ya no existe."],
  badRequest: ["Pedido inválido.", "Invalid request.", "Solicitud no válida."],
  phoneGone: [
    "O celular se desconectou. Conecte de novo para continuar.",
    "The phone disconnected. Connect it again to continue.",
    "El teléfono se desconectó. Vuelve a conectarlo para continuar.",
  ],
  unknownError: ["Não foi possível concluir. Tente de novo.", "Couldn't finish. Try again.", "No se pudo completar. Vuelve a intentarlo."],
  openSettings: ["Abrir Ajustes", "Open Settings", "Abrir Ajustes"],
} satisfies Record<string, Row>;

export type PhoneKey = keyof typeof copy;
export type PhoneText = (key: PhoneKey, slots?: Record<string, string | number>) => string;

export function phoneText(lang: string): PhoneText {
  const i = lang === "en" ? 1 : lang === "es" ? 2 : 0;
  return (key, slots) => {
    let text: string = copy[key][i];
    if (slots) for (const [k, v] of Object.entries(slots)) text = text.split("{" + k + "}").join(String(v));
    return text;
  };
}

/** Singular or plural row by `n`. */
export function count(t: PhoneText, one: PhoneKey, many: PhoneKey, n: number, slots: Record<string, string | number> = {}) {
  return t(n === 1 ? one : many, { n, ...slots });
}

/**
 * Errors of the conversation commands outside the shared error vocabulary: "missing" is a
 * phone forgotten meanwhile, "invalid" a bad cursor or name. The rest keeps its own text.
 */
export function historyError(error: unknown): PhoneKey | undefined {
  const code = String(error).trim();
  return code === "missing" ? "conversationGone" : code === "invalid" ? "badRequest" : undefined;
}

/** Error code of `exchange_action` to its text key. */
export function actionError(error: unknown): PhoneKey {
  const code = String(error).trim();
  if (
    code === "storage_full" ||
    code === "folder_denied" ||
    code === "folder_missing" ||
    code === "quota" ||
    code === "receipt_conflict" ||
    code === "upload_lost"
  )
    return code;
  // The phone left (disconnected or its connection expired): connect it again.
  if (code === "offline" || code === "session_expired") return "phoneGone";
  return "unknownError";
}
