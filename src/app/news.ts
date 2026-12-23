// Novidades, da versão mais nova para a mais antiga. Textos em [pt, en, es], para usar com w(...item.title).
import { PLATFORM } from "../lib/platform";

type Words = [string, string, string];
export type NewsAction = { command: string } | { screen: "sources" | "time" } | { settings: string };
export type NewsItem = {
  id: string;
  title: Words;
  body: Words;
  action: Words;
  run: NewsAction;
  /** Only while christmasAvailable(new Date()). */
  christmas?: true;
};

/** The version this screen talks about, which a release with only fixes leaves as it is. */
export const NEWS_VERSION = "2.1.0";
export const NEWS_TITLE: Words = [
  `Novidades da ${NEWS_VERSION}`,
  `What’s new in ${NEWS_VERSION}`,
  `Novedades de la ${NEWS_VERSION}`,
];
/** Over the older items: whoever skipped 2.0.0 sees them for the first time. */
export const NEWS_BEFORE: Words = ["Chegou na 2.0.0", "Arrived in 2.0.0", "Llegó en la 2.0.0"];

export const NEWS_2_1_0: NewsItem[] = [
  {
    id: "nostalgia",
    title: ["Tema Nostalgia", "Nostalgia theme", "Tema Nostalgia"],
    // The visualizations read the sound of the player, which only works on Windows.
    body:
      PLATFORM === "windows"
        ? [
            "O Boladão como um programa de 2001: menu Iniciar, papel de parede e visualizações que dançam com a música.",
            "Boladão as a program from 2001: a Start menu, a desktop picture and visualizations that dance to the music.",
            "Boladão como un programa de 2001: menú Inicio, fondo de escritorio y visualizaciones que bailan con la música.",
          ]
        : [
            "O Boladão como um programa de 2001: janelas azuis, menu Iniciar e papel de parede.",
            "Boladão as a program from 2001: blue windows, a Start menu and a desktop picture.",
            "Boladão como un programa de 2001: ventanas azules, menú Inicio y fondo de escritorio.",
          ],
    action: ["Abrir Aparência", "Open Appearance", "Abrir Apariencia"],
    run: { settings: "appearance" },
  },
];

export const NEWS_2_0_0: NewsItem[] = [
  {
    id: "phone",
    title: ["Boladão no celular", "Boladão on your phone", "Boladão en el teléfono"],
    body: [
      "Na mesma rede, baixe pelo celular e passe arquivos entre ele e o computador, sem instalar nada.",
      "On the same network, download from your phone and move files between it and the computer, with nothing to install.",
      "En la misma red, descarga desde el teléfono y pasa archivos entre él y el equipo, sin instalar nada.",
    ],
    action: ["Abrir Celulares", "Open Phones", "Abrir Teléfonos"],
    run: { command: "phone" },
  },
  {
    id: "received",
    title: ["Receber com um clique", "Receive in one click", "Recibir con un clic"],
    body: [
      "Os arquivos do celular entram com um clique em Aceitar, direto na pasta que você definiu.",
      "Files from your phone arrive with one click on Accept, straight into the folder you chose.",
      "Los archivos del teléfono llegan con un clic en Aceptar, directo a la carpeta que elegiste.",
    ],
    action: ["Abrir Arquivos recebidos", "Open Received files", "Abrir Archivos recibidos"],
    run: { settings: "received" },
  },
  {
    id: "studio",
    title: ["Oficina com vários trechos", "Workshop with multiple clips", "Taller con varios cortes"],
    body: [
      "Corte vários trechos e exporte em formatos diferentes de uma vez, sem alterar o original.",
      "Cut several clips and export them in different formats at once, without changing the original.",
      "Haz varios cortes y expórtalos en distintos formatos a la vez, sin cambiar el original.",
    ],
    action: ["Abrir a Oficina", "Open the Workshop", "Abrir el Taller"],
    run: { command: "studio" },
  },
  {
    id: "sources",
    title: ["Acompanhe playlists e canais", "Follow playlists and channels", "Sigue playlists y canales"],
    body: [
      "O Boladão confere playlists e canais no horário escolhido e traz só os itens novos.",
      "Boladão checks playlists and channels on your schedule and brings in only the new items.",
      "Boladão revisa playlists y canales en el horario que elijas y trae solo los elementos nuevos.",
    ],
    action: ["Abrir Acompanhamentos", "Open Following", "Abrir Seguimiento"],
    run: { screen: "sources" },
  },
  {
    id: "time",
    title: ["Agenda e ação ao concluir", "Schedule and finish action", "Horario y acción al terminar"],
    body: [
      "Programe downloads e limites de banda e suspenda ou desligue o computador quando a fila terminar.",
      "Schedule downloads and bandwidth limits, then sleep or shut down the computer when the queue ends.",
      "Programa descargas y límites de banda, y suspende o apaga el equipo cuando termine la cola.",
    ],
    action: ["Abrir Agenda", "Open Schedule", "Abrir Horario"],
    run: { screen: "time" },
  },
  {
    id: "christmas",
    title: ["Tema de Natal", "Christmas theme", "Tema navideño"],
    body: [
      "Neve acumulando no rodapé, varal de luzes e “Feliz Natal” escrito à mão até 2 de janeiro.",
      "Snow piling up on the status bar, string lights and a handwritten “Merry Christmas” until January 2.",
      "Nieve acumulada abajo, guirnalda de luces y un “Feliz Navidad” a mano hasta el 2 de enero.",
    ],
    action: ["Abrir Aparência", "Open Appearance", "Abrir Apariencia"],
    run: { settings: "appearance" },
    christmas: true,
  },
];
