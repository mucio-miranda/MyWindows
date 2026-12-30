# MyWindows

Widgets, ilha, barra de tarefas e fundo animado para o Windows 11, com o mesmo material de vidro em tudo. Feito em Tauri 2, Rust e TypeScript.

Projeto pessoal, sem fins comerciais.

![Widgets, ilha e barra de tarefas sobre o fundo de chuva](docs/widgets.jpg)

## Recursos

### Ilha

![A ilha em cápsula, encaixada no topo de um navegador e quadrada](docs/ilha.jpg)

Uma peça de vidro com relógio, som, Spotify, apps, notificações, clima, Wi-Fi e uso do computador. Cada botão abre uma folha própria.

- **Dois formatos:** cápsula no topo da tela ou quadrada na lateral.
- **Encaixe em apps:** com um app maximizado, ela ocupa o trecho livre da barra de título, sem cobrir abas nem botões. Com pouco espaço, encolhe até sobrar só o mascote.
- **Posição:** arraste por qualquer ponto, até para outro monitor. A ordem dos itens fica nos ajustes, numa lista de arrastar.
- **Spotify:** capa, posição, volume próprio e um botão para salvar a música. Com a conta conectada no painel, mostra também a fila, as playlists, o aleatório e a repetição.
- **Mascote:** segue o mouse com os olhos e abre a conversa com o Sherex, por texto ou por um áudio (Ctrl+Shift+Espaço). O botão direito liga o modo voz, uma chamada contínua em que ele responde falando; de novo, encerra. Peça silêncio e ele se cala na hora, até você chamar pelo nome. Arraste-o para fora e ele vira um avatar solto na tela, com a conversa ao lado. Para devolver, solte-o na ilha ou clique no lugar vazio dele.

### Sherex

O agente da ilha, movido pelo Claude Code instalado no computador. Ele reabre as sessões do Claude Code que estavam abertas ao desligar, abre projetos no terminal, abre apps e sites, toca no Spotify suas músicas curtidas ou a banda, a música, o álbum ou a playlist que você pedir, controla o som e o volume da própria voz e guarda lembranças. Um trabalho longo, como uma pesquisa, vira uma sessão na pasta do projeto, já com o pedido entregue. As sessões abrem em abas do [Warp](https://www.warp.dev) ou, sem ele, no terminal padrão.

No YouTube, ele busca e já dá play na aba aberta, seja vídeo ou playlist. Também mostra as abas do Chrome, vai até uma delas e manda recados para sessões do Claude Code que já estão abertas. No modo voz, pode ler e clicar em páginas pela extensão [Claude in Chrome](https://code.claude.com/docs/en/chrome), se ela estiver instalada.

O que ele conhece fica em `%APPDATA%\local.mywindows\sherex`: `projetos.json` tem os projetos (na primeira vez, as pastas de Documentos com git ou Claude Code), `sobre.md` é um texto livre sobre você e `memoria.md` guarda as lembranças. Os trabalhos entregues ficam em `pedidos`.

O cérebro reúne suas notas em Markdown, de qualquer pasta, como um cofre do Obsidian. O Sherex procura nelas quando você pergunta, e uma tela própria mostra tudo por projeto e por tema, que você mesmo cria: decidir o que fica, marcar para que serve, mudar várias de uma vez e remover com desfazer. A tela abre numa rede: listas, itens, projetos e anotações viram pontos ligados entre si, que se arrastam, aproximam e acendem com a busca. Ela abre em Painel > Sherex, pela bandeja ou com o botão direito no ícone do MyWindows. As pastas ficam em `cerebro.json`, no formato `[{ "nome": "Ideias", "pasta": "C:\\Notas", "gerencia": true }]`; sem `gerencia`, a pasta é só para leitura.

"Salva isso" guarda um site, ferramenta, livro ou ideia na lista certa, sem repetir. As listas são arquivos Markdown na subpasta `Listas` da pasta marcada com `"gerencia": true`; cada parte pode ser uma tabela ou uma lista com marcadores.

"Quero começar um projeto" cria a pasta com guia, a ideia escrita, git local e a primeira sessão do Claude Code. Os tipos de projeto, as pastas de cada um e as regras podem ser definidos em `novo-projeto.json`, na pasta de dados do Sherex; sem ele, valem os tipos código e conteúdo, em `Documentos\Projetos`.

Para a música, é preciso ter Spotify Premium e criar um app gratuito no [Spotify for Developers](https://developer.spotify.com/dashboard), com o Redirect URI `http://127.0.0.1:43117/callback`. Depois, cole o Client ID em Painel > Sherex. A autorização vale por 6 meses.

### Barra de tarefas

![A barra de tarefas com o mouse em cima de um ícone](docs/barra.jpg)

Substitui a do Windows, com uma barra em cada monitor.

- **Ícones:** ampliam sob o mouse, saltam enquanto o app abre e mostram prévias ao vivo das janelas.
- **Lixeira:** no estilo do macOS, com animação ao apagar um arquivo e ao esvaziar.
- **Bandeja:** abre pela seta no fim da barra.
- **Segurança:** se o MyWindows fechar ou travar, a barra do Windows volta sozinha.

### Widgets

A coleção é aberta: novos widgets entram aos poucos, conforme a vontade.

- **Uso do Claude:** consumo do limite de 5 horas e da semana, e tokens do mês.
- **Criptomoedas:** preço ao vivo, em real ou dólar.
- **Pergunte ao Claude:** campo para perguntas rápidas, com um botão que abre a sessão completa.
- **Clima:** agora, próximas horas e a semana, com o fundo da cor do céu da cidade.
- **Relógio:** de ponteiros ou digital, com fuso de outras cidades.

Cada widget tem os próprios ajustes, a maioria em mais de um formato, e dá para ter vários do mesmo tipo. Um widget novo é um arquivo em `src/widgets` e uma linha no índice.

![Widgets em formatos menores e a ilha quadrada sobre um fundo neon](docs/widgets-neon.jpg)

### Personalização

- **Fundo animado:** chuva escorrendo no vidro sobre uma cidade à noite, ou sobre uma imagem à escolha. Os widgets refratam o fundo.
- **Cursores:** três estilos próprios, Vidro, Grafite e Neon. Dá para voltar aos antigos com um clique.
- **Mods:** instala, liga, desliga e ajusta mods do [Windhawk](https://windhawk.net).

![Os três estilos de cursor](docs/cursores.png)

## Material de vidro

Inspirado no material do iOS 27. Um shader calcula a refração e a dispersão da luz sobre o que está atrás de cada peça.

O texto alterna entre claro e escuro conforme o fundo, para manter a leitura. Em Aparência, um controle vai do mais transparente ao mais tingido.

## Próximos passos

- [ ] Mascote com mais ações no computador, sempre com confirmação
- [ ] Mais fundos animados, com o vidro acompanhando o movimento
- [ ] Widget do WhatsApp, com opção de recolher para privacidade
- [ ] Mais widgets e temas

## Instalação

Requisitos: Windows 11, [Node.js](https://nodejs.org), [Rust](https://rustup.rs) e as ferramentas C++ do Visual Studio Build Tools.

```
npm install
npx tauri build --no-bundle
```

O programa sai em `src-tauri/target/release/mywindows.exe`. Os widgets do Claude precisam do [Claude Code](https://code.claude.com) instalado e com login feito, e a seção Mods, do Windhawk 2.0 ou mais novo.

### Voz (opcional)

O modo voz usa a [chamada de voz do app do Claude](https://code.claude.com/docs/en/desktop#talk-to-claude-in-a-voice-call), numa sessão com as instruções e as ferramentas do Sherex. É preciso ter o app instalado, com a sua conta. Ele roda em segundo plano, com a janela transparente, e só aparece se precisar de uma permissão sua.

No áudio avulso, pelo microfone da conversa, a fala é transcrita no próprio computador, com o [whisper.cpp](https://github.com/ggml-org/whisper.cpp). Baixe o `whisper-server` e um modelo, e crie `%APPDATA%\local.mywindows\voice.json`:

```json
{ "server": "C:/caminho/whisper-server.exe", "model": "C:/caminho/modelo.bin", "language": "pt" }
```

O mesmo Whisper ouve o nome durante o silêncio: a chamada é desligada, o microfone é ouvido só no seu computador e nada é gravado. Um modelo pequeno, como o `ggml-small-q5_1`, basta para isso e ocupa cerca de 460 MB da placa de vídeo; indique-o em `name_model`. Sem o Whisper, a chamada fica ligada e muda até você chamar.

Testado em um único computador até agora. Se encontrar um problema, abra uma issue.

## Desenvolvimento

Rust no sistema e TypeScript sem framework na interface.

| Para criar | Onde |
|---|---|
| Widget | um arquivo em `src/widgets` e uma linha em `src/widgets/index.ts` |
| Ferramenta do Sherex | uma entrada em `tools` e outra em `call`, em `src-tauri/src/agent.rs` |
| Item da ilha | uma entrada em `src/island/items.ts` e, se abrir algo, uma folha em `src/island/sheet.ts` |
| Fundo animado | uma entrada em `SCENES`, em `src-tauri/src/live.rs` |
| Tema | uma entrada em `src/themes/index.ts` e um CSS |
| Estilo de cursor | uma entrada em `styles`, em `src/cursors/index.ts` |
| Seção do painel | uma entrada em `sections`, em `src/panel/index.ts` |

## Privacidade

- Nenhum dado é coletado, e o projeto não tem servidor. As configurações ficam no computador, em `%APPDATA%\local.mywindows`.
- O widget de uso lê o login do Claude Code e o envia só à Anthropic, para consultar o limite. Esse endereço não é documentado e pode deixar de funcionar.
- As perguntas ao Claude contam no limite do seu plano. Dentro do widget, ele só pesquisa na web, sem acesso aos seus arquivos.
- O Sherex é instruído a usar só as ferramentas dele, sem ler seus arquivos nem rodar comandos livres. No modo voz, soma a elas os recados entre sessões e a extensão do Chrome, que segue as permissões do Claude. A cada pergunta, o Claude recebe os nomes e as pastas dos projetos, o `sobre.md` e a memória e, quando você pede, os títulos das sessões, os nomes das abas do Chrome e o conteúdo da página em que ele for mexer.
- O cérebro lê só as pastas listadas em `cerebro.json`, na pasta de dados do Sherex, e guarda no computador um índice do texto delas. A tela dele só muda pastas marcadas com `"gerencia": true`: escreve no cabeçalho da nota e move o que você remove para `_apagados`, na própria pasta. O Claude só recebe os trechos achados quando o Sherex procura. "Salva isso" escreve só na subpasta `Listas` dela.
- O áudio avulso é transcrito no computador e descartado: só o texto vai para o Claude. No modo voz, quem ouve é o app do Claude, e o áudio da chamada vai para a Anthropic.
- O acesso ao Spotify fica cifrado para a sua conta do Windows e só é enviado ao próprio Spotify. Ele permite ver suas playlists, aparelhos e músicas curtidas, salvar ou tirar a música atual e comandar a reprodução. As capas da fila vêm dos servidores do Spotify.
- A ilha lê as notificações do banco local do Windows, só para mostrar. Do teclado, ela repara apenas na tecla Windows apertada sozinha, e dá para desligar isso.
- Para a bandeja, a barra recebe os ícones que os programas mandam ao Windows e os repassa a ele. Para salvar uma música, ela lê o nome do botão de salvar na janela do Spotify. Nada disso sai do computador.
- O clima vem do Open-Meteo, que recebe o que você digita na busca e a cidade escolhida.
- Mudar um mod sempre passa pela confirmação de administrador do Windows. O MyWindows em si nunca roda como administrador.
- Os preços vêm da API pública da Binance.
- Para se encaixar em um app, a ilha olha os pixels da faixa do topo da tela, e o vidro olha o que está atrás dele. Essas imagens ficam só na memória e são descartadas.
- O desenho da lixeira é baixado do GitHub uma vez.
- Os fundos vêm do GitHub e as fotos do Unsplash, só quando você abre a seção Fundo ou escolhe um. A página do fundo roda sem acesso à internet nem ao resto do app.

## Créditos

Estes itens não estão no repositório. O app os baixa da página de cada autor, e as licenças não permitem uso comercial:

- O desenho da lixeira vem do [WinMac](https://github.com/Asteski/WinMac), de Asteski.
- O fundo de chuva é o [Rainy Window](https://github.com/rocksdanister/rain), de rocksdanister, sobre o Heartfelt, de Martijn Steinrucken.

As fotos de cidade são do [Unsplash](https://unsplash.com), de Himmel S, Valentin Beauvais, Steven Li, Nat e Natalya Letunova. O papel de parede azul das imagens da ilha e da barra é o padrão do Windows 11, da Microsoft.

Sem vínculo com Anthropic, Apple, Microsoft, Binance ou Windhawk. Os mods são dos seus autores.
