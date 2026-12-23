# Conectar celular

O Boladão também funciona pelo celular: você baixa por ele e passa arquivos entre ele e o computador, no navegador, sem instalar nada. Os dois só precisam estar na mesma rede: o computador pode estar no cabo e o celular no Wi-Fi. A página e os arquivos prontos funcionam mesmo sem internet; para baixar algo novo, o computador precisa alcançar a plataforma de origem.

## Conectar

1. No rodapé do Boladão, clique no ícone de celular (ou use <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>M</kbd>) e escolha **Abrir conexão**. Se o computador tiver mais de uma rede, escolha antes o endereço IPv4 da rede de casa.
2. No celular, aponte a câmera para o QR Code. Também dá para abrir no navegador o endereço exibido, com `http://` e a porta, e digitar o **código de acesso** de seis números.
3. O código muda a cada 2 minutos e vale para um celular. Depois de cada conexão, um código novo aparece na hora.

A página guarda no navegador uma chave aleatória do aparelho. Ao conectar de novo com o mesmo navegador, a conversa continua de onde parou e a conexão anterior desse navegador termina. O computador guarda só o resumo (SHA-256) dessa chave.

## Vários celulares

Até 4 celulares ficam conectados ao mesmo tempo, cada um na sua conversa.

- Para conectar mais um, use **Conectar outro celular**, no painel **Celulares**: o QR Code, o código e o endereço aparecem no próprio painel. O código que conectou um aparelho não serve para o próximo.
- Com 4 conectados, o painel não mostra código e **Conectar outro celular** fica desligado. Um quinto celular vê o aviso de que o computador chegou ao limite de celulares conectados.
- **Desconectar**, na conversa, desconecta só aquele celular. No celular, o botão de conexão no topo da página também desconecta só ele. **Encerrar conexão** fecha o servidor e desconecta todos de uma vez.
- Cada celular vê só o que é dele: os próprios arquivos, envios, pedidos e mensagens da conexão atual. A página não mostra os outros celulares, nem os nomes nem quantos estão conectados.
- Cada conexão é independente. Ficar ausente, vencer por inatividade ou desconectar não afeta os outros celulares.
- Os recursos do computador são divididos entre os celulares. Um aparelho com muitos envios ou downloads não toma a vez dos outros.

## Conversas

Cada celular aparece no painel **Celulares** como uma conversa, no estilo de um aplicativo de mensagens:

- a lista mostra o nome do aparelho, se ele está conectado, ausente ou desconectado, a última mensagem e as não lidas;
- dentro da conversa ficam os textos, os links, os pedidos de download e os arquivos trocados, com **Aceitar**, **Recusar**, **Alterar destino** e **Mostrar na pasta**;
- o campo de baixo manda um texto ou anexa arquivos para aquele celular.

O nome vem do navegador ("iPhone · Safari", "Android · Chrome") e pode ser trocado em **Mais opções → Renomear**.

**O histórico fica só no computador**, no banco do Boladão. O celular vê apenas o que aconteceu na conexão atual, e uma conversa antiga nunca devolve a ele acesso a arquivos antigos. **Esquecer este celular** apaga o histórico da conversa no computador e desconecta o aparelho, se ele estiver conectado. Os arquivos já salvos continuam nas pastas.

## Baixar pelo celular

1. Cole o link público de um áudio ou vídeo, ou um lote de até 12 endereços. De um texto com um link no meio, a página aproveita só o link. Para uma playlist ou um canal, toque em **Analisar lista ou canal** e escolha até 100 itens.
2. Escolha áudio ou vídeo, o formato e, se quiser, um preset. As opções seguem as mesmas regras do computador; o que não estiver disponível aparece com o motivo. Cada pedido aceita até quatro formatos.
3. Em **Trechos**, arraste os marcadores de início e fim, mova a seleção inteira ou digite os tempos. A amostra já considera o tempo inicial do link. Um GIF tem no máximo 60 s, a mesma regra do link no computador e da Oficina.
4. Para trocar a capa, escolha uma imagem JPEG ou PNG de até 20 MB e ajuste o recorte. Só o quadrado confirmado, de 800 × 800, vai para o computador. Cada conexão aceita até 12 capas.
5. Em **Destino e horário**, mantenha **Este celular**, ligue a cópia no computador ou escolha **Computador**, e toque em **Baixar**.

O pedido entra direto na Fila do computador, sem aprovação, e a página mostra **Na fila** na hora. Assim dá para usar o Boladão longe do computador. Com destino no celular, o que o computador já tem na Biblioteca vai direto para **Recebidos**, sem baixar de novo, e a página diz quantos: *2 enviados da Biblioteca do computador*. Com destino só no computador, os itens que já estavam baixados ou na fila ficam de fora, como no computador: *2 já estavam baixados ou na fila* ou *Tudo já estava baixado ou na fila*.

A análise de um link continua válida enquanto você usa a página, até 60 minutos sem uso.

### Direto na fila ou com aprovação

Em *Ajustes → Celular → Downloads pedidos pelo celular*:

- **Direto na fila** é o padrão.
- **Pedir aprovação no computador** volta às regras de aprovação. Um pedido espera na conversa daquele celular quando tem mais de 4 downloads, cópia no computador, duração desconhecida, horário marcado, capa, Oficina, prioridade, acompanhamento ou um item já baixado. Os outros pedidos continuam entrando direto.

Nos dois modos:

- **Trava de segurança.** Com 400 downloads ainda não terminados que um celular pôs na fila sem aprovação, ou 800 de todos os celulares juntos, os próximos pedidos esperam aprovação no computador.
- **Acompanhamentos.** Um acompanhamento pedido pelo celular é criado no computador, e cada item novo dele espera revisão lá.
- **Aviso antes de enviar.** Quando um pedido vai esperar aprovação, a página mostra *Requer aprovação no computador* antes do envio e *Aguardando aprovação no computador* depois. Pedidos esperando aprovação vencem em 10 minutos.
- **Arquivos.** Mandar e receber arquivos continua pedindo autorização no computador.

Quando a plataforma pede login, a página oferece **Enviar para revisar no computador**. O link aparece na conversa, e só quem está no computador decide abrir em **Baixar**, onde a consulta pode usar a conta de *Ajustes → Contas*. O celular nunca recebe cookies, contas nem caminhos do computador.

## Receber arquivos no computador

O celular manda primeiro a lista de arquivos. Na conversa, o pedido aparece com **Aceitar** e a pasta de destino logo abaixo:

- **Aceitar** começa o envio para a pasta padrão. No Windows, ela é `Downloads\Boladao - Recebidos`.
- **Alterar destino** vale só para aquele envio. Depois de escolher a pasta, **Usar como padrão** guarda a escolha para os próximos.
- **Retirar** tira um arquivo do pedido antes de aceitar.
- Ao terminar, **Mostrar na pasta** abre o arquivo no Explorador. "Recebido" só aparece depois que o arquivo foi conferido e gravado na pasta final.

Em **Opções de recebimento**, *Aceitar próximos envios deste celular até desconectar* evita a pergunta durante aquela conexão. Conversões, transcrição e devolução de resultados continuam pedindo aprovação. **Voltar a perguntar** desliga a permissão na hora.

### Ajustes → Celular → Arquivos recebidos

| Ajuste | Padrão | Faixa |
|---|---|---|
| Pasta de destino | `Downloads\Boladao - Recebidos` | qualquer pasta que o Boladão possa gravar, fora das pastas do sistema |
| Por arquivo | 8 GiB | até 8 GiB |
| Por envio | 16 GiB | até 16 GiB |
| Por conexão | 32 GiB | de 1 a 256 GiB |
| Manter livre no disco | 256 MiB | de 256 MiB a 64 GiB |

A mesma seção mostra se o aceite automático está ligado e para quais celulares, com **Voltar a perguntar**. Os limites por arquivo, por envio e por conexão valem para cada celular. O espaço livre é um só: a conta considera os envios pendentes de todos os celulares na mesma unidade. São aceitos até 100 itens por pedido.

Se a pasta padrão sumir, o Boladão a cria de novo e avisa. Ele nunca troca de pasta em silêncio.

### Envios interrompidos

- O celular manda cada arquivo em blocos de 4 MiB. Se a tela apagar, você trocar de app ou o Wi-Fi cair, o envio continua sozinho, do ponto em que parou, quando o computador volta a responder.
- Se a página recarregar, ela mostra **Envio em aberto**: escolha os mesmos arquivos na mesma ordem. O que já chegou é conferido de novo antes de continuar.
- Se o parcial sumir no computador, a página mostra a falha com **Tentar de novo**; o envio nunca aparece como cancelado nesse caso.
- **Cancelar item** descarta o parcial daquele arquivo e mantém os outros.
- No Modo Jogo, o computador segura os envios novos. A página mostra o aviso e tenta de novo sozinha quando o jogo fecha.

## Mandar do computador para o celular

- Em **Baixar**, escolha **Baixar em → Celular**. *Manter uma cópia no computador* vem ligado.
- Na Fila e na Biblioteca, use **Enviar ao celular** num item pronto.
- Na conversa, anexe arquivos pelo clipe ou escreva um texto.

Com dois ou mais celulares conectados, um menu escolhe o aparelho pelo nome. Se ele desconectar, o destino volta para o computador.

O computador entrega os arquivos em blocos de 128 KiB, e o navegador do celular pode retomar uma faixa de bytes. No celular, os arquivos ficam em **Recebidos**, com **Salvar no celular**; quem decide a pasta é o navegador. No iPhone e no iPad, o Safari salva no app Arquivos, em Downloads. Para levar um vídeo ao app Fotos, abra-o e toque em *Compartilhar → Salvar Vídeo*. Os temporários ficam disponíveis por 24 horas depois de prontos. Para guardar uma cópia no computador, use a ação de salvar na Fila.

## Privacidade e segurança

- **Só na rede local.** O servidor começa desligado, usa uma porta efêmera numa interface IPv4 privada e fecha ao sair do app. Nunca encaminhe essa porta pelo roteador. A conexão usa HTTP sem criptografia: use só redes de confiança.
- **Convite de uso único.** O convite fica no fragmento da URL. A página o troca por um cookie de sessão `HttpOnly` e `SameSite=Strict`, próprio daquele celular. Uma página aberta e visível mantém a conexão ativa. Sem atividade, ela vence em 30 minutos, ou em 24 horas enquanto houver um download daquele celular na fila ou arquivos prontos para ele. Com os quatro lugares ocupados, arquivos parados não seguram o último: depois de 30 minutos, o celular ausente há mais tempo, sem nada na fila, dá lugar a outro.
- **Código de acesso.** Cada endereço que erra o código espera cada vez mais antes de tentar de novo. Depois de 6 erros, o código muda. Depois de 18 erros, novas conexões travam até alguém gerar um código novo no computador. Os celulares já conectados continuam conectados.
- **Um celular não alcança o outro.** O cookie de um celular não vale para outro. Um id de arquivo, envio, pedido ou capa de outro aparelho responde como se não existisse.
- **Arquivos recebidos.** No Windows, cada arquivo recebido ganha a marca de "baixado da internet" (`Zone.Identifier`), como um download do navegador. Executáveis, scripts, atalhos e imagens de disco (como `.exe`, `.msi`, `.bat`, `.ps1`, `.vbs`, `.scr`, `.lnk`, `.url`, `.iso` e `.vhd`) são recusados. Um arquivo recebido nunca abre sozinho nem entra na Biblioteca.
- **Pastas do sistema.** A pasta de recebidos não pode ser uma pasta do sistema nem a pasta do app. A comparação é feita por componente do caminho, então uma pasta chamada, por exemplo, `Windows Backup` dentro de Documentos continua permitida.
- **Pedidos do celular.** Usam só links públicos aceitos, com cache próprio, sem herdar contas nem argumentos extras do computador, e sempre passam pelo limitador de banda. São até 100 pedidos por conexão, com no máximo seis esperando aprovação.
- **Mensagens de erro.** Toda falha do servidor volta para a página com um código, e a página mostra a mensagem certa com uma ação, como **Tentar de novo**, **Escolher arquivo** ou **Colar outro link**.

## Se o celular não conectar

1. Confira se o celular está na mesma rede e se o computador está ligado e fora da suspensão. Redes de convidados e roteadores com isolamento entre aparelhos bloqueiam a conexão.
2. Se houver vários endereços, encerre a conexão, escolha o IPv4 da rede de casa e abra outra. Ao trocar de endereço, o servidor anterior é encerrado.
3. Se o sistema pedir permissão, autorize o Boladão só em redes privadas. Mantenha o firewall ligado.
4. Abra o endereço completo, com `http://` e a porta, e use o código que está na tela agora.
5. Uma aba suspensa pode perder a conexão de eventos. Volte para a página no mesmo navegador. Se a conexão venceu, conecte de novo pelo QR Code.
6. Se a página avisar que o computador chegou ao limite de celulares conectados, desconecte um aparelho na conversa dele e tente de novo com o código que aparecer.

## Desenvolvimento e verificação

A página do celular é um build Vite separado, em `src/mobile`, que o Rust incorpora ao executável com `include_dir`. Axum e Hyper atendem o HTTP e os eventos SSE sobre o Tokio; `if-addrs` lista as interfaces, `qrcode` gera a matriz local, `mime_guess` identifica os tipos e `tokio-util` e `async-stream` cuidam do cancelamento e do streaming. Não há servidor de desenvolvimento exposto na rede.

Depois de preparar os motores conforme o README, rode no diretório do projeto:

```powershell
npm run build
npm test
cargo test --manifest-path src-tauri/Cargo.toml
npx tauri build --no-bundle --features local-preview
```

O recurso opcional `local-preview` usa um perfil `Boladao-Preview` separado e desliga a atualização automática do app. No Windows, a instância e a pasta do WebView também são separadas. Os builds normais continuam com o perfil e o fluxo oficial de atualização. Para testar mudanças na página do celular, rode `npm run build:mobile` e compile o binário de novo.

## Roteiro em aparelhos físicos

- No Safari do iOS e no Chrome ou Firefox do Android: QR Code, código de acesso, recarga, tela bloqueada, volta da rede, rotação e teclado. A página não pode transbordar na largura.
- Os seis temas e os três idiomas: contraste, nome longo, acentos e redução de movimento.
- Um link de áudio e outro de vídeo: pausar, retomar, cancelar e comparar o arquivo recebido com o resultado no computador.
- Direto na fila: com o padrão, um link pedido longe do computador aparece como **Na fila** na hora, sem *Aguardando aprovação no computador*. Pedir de novo o mesmo link enquanto o primeiro ainda está na fila mostra *Já estava baixado ou na fila*; depois que ele termina, um pedido novo baixa de novo para o celular, porque o que vai só para o celular não fica na Biblioteca. Com a cópia no computador ligada, o mesmo link pedido de novo vai direto para **Recebidos** como *Enviado da Biblioteca do computador*. Com destino **Computador**, um lote com itens repetidos entra na fila e diz quantos ficaram de fora.
- Com **Pedir aprovação no computador**, um pedido agendado ou com cópia no computador mostra *Requer aprovação no computador*, espera na conversa e responde a **Aceitar** e **Recusar**. Um link simples continua entrando direto.
- A trava de segurança, com 400 downloads pendentes de um celular ou 800 de todos, é conferida pelos testes automáticos (`cargo test`).
- No desktop, com o celular como destino: fila normal e prioritária, lote, playlist, legendas e Oficina, com e sem cópia no computador, e o envio de um item pronto da Biblioteca.
- A conversa: texto nos dois sentidos, pedido de envio aceito e recusado, **Alterar destino**, **Renomear** e **Esquecer este celular**.
- Dois celulares ao mesmo tempo, de preferência um iPhone e um Android: conectar o segundo por **Conectar outro celular** e conferir que o código usado pelo primeiro não conecta o segundo. Trocar textos e arquivos com os dois, nos dois sentidos, ao mesmo tempo.
- Isolamento: cada página mostra só os próprios arquivos, pedidos e mensagens, e nada nela indica que há outro celular. Desconectar um durante um envio grande não interrompe o envio do outro.
- Limite: com 4 conectados, o painel não mostra código e **Conectar outro celular** fica desligado, com o motivo na dica. Um quinto celular que abrir o endereço e digitar um código vê o aviso de limite, e a tentativa não conta como erro. Desconectar um aparelho libera a vaga, e um código novo aparece.
- O mesmo navegador em outra aba: conectar de novo encerra a conexão anterior, e o painel continua com uma conversa só para ele.
- Desconectar durante um envio grande. Conectar outro aparelho e conferir que nada da conexão anterior aparece nele. Encerrar pela bandeja com dois celulares conectados e conferir que os dois saem e a porta fecha.
- Repetir com Wi-Fi e cabo no Windows. Linux e macOS são conferidos pelo CI antes da distribuição.
