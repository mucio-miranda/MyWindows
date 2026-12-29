# MyWindows

Eu só queria dois widgets para a minha área de trabalho: um com o preço do bitcoin e outro mostrando quanto do meu limite do Claude eu já tinha gastado.

Achei alguns prontos, mas cada um era um app separado, com uma cara diferente. Aí veio a pergunta perigosa: "e se eu fizesse o meu?"

Este é o resultado: um projeto por diversão, sem nenhuma intenção comercial, para deixar o meu Windows com a minha cara. Se servir para deixar o seu com a sua, melhor ainda.

## O que ele já faz

### A ilha

![A ilha em cápsula, encaixada no topo de um navegador e quadrada](docs/ilha.png)

Uma peça de vidro com relógio, som, Spotify, apps, notificações, clima, Wi-Fi e uso do computador. Cada botão abre uma folha própria.

- **Dois formatos:** cápsula no topo da tela ou quadrada na lateral.
- **Sai da frente:** com um app maximizado, ela acha o trecho livre da barra de título e se encaixa ali, sem cobrir abas nem botões. Se você abre abas demais, ela vai encolhendo até sobrar só o mascote.
- **Vai aonde você quiser:** arraste por qualquer ponto, até para outro monitor. A ordem dos itens fica nos ajustes, numa lista de arrastar.
- **Spotify:** volume só dele e um coração para salvar a música.
- **Mascote:** o bichinho do Claude mora nela, segue o mouse com os olhos e conversa com você, por texto ou por voz (Ctrl+Shift+Espaço).

### A barra de tarefas

![A barra de tarefas com o mouse em cima de um ícone](docs/barra.png)

A minha, no lugar da do Windows, uma em cada monitor.

- **Ícones:** crescem como uma onda sob o mouse, saltam enquanto o app abre e mostram as janelas ao vivo.
- **Lixeira:** com o desenho da do Mac. O papel cai dentro quando você apaga algo, e ela sacode quando esvazia.
- **Bandeja:** mora na seta do fim.
- **Plano B:** se o MyWindows cair, a barra do Windows volta sozinha.

### Os widgets

- **Uso do Claude:** quanto já foi do limite de 5 horas e da semana, e os tokens do mês. Para eu parar de descobrir que acabou só quando acaba.
- **Criptomoedas:** preço ao vivo, em real ou dólar. Olhar não faz subir, já testei.
- **Pergunte ao Claude:** uma pílula para perguntas rápidas. Se a conversa render, um botão abre a sessão completa.
- **Clima:** agora, próximas horas e a semana, com o fundo da cor do céu da sua cidade.
- **Relógio:** de ponteiros ou digital, com fuso de outras cidades. Sim, o Windows já tem um. Este é mais bonito.

Cada widget tem os próprios ajustes, e dá para ter vários do mesmo tipo.

![Widget Perguntar ao Claude](docs/perguntar.png)

### O resto da decoração

- **Fundo animado:** chuva escorrendo no vidro sobre uma cidade à noite, ou sobre a imagem que você escolher. Os widgets refratam a cidade junto.
- **Cursores:** três estilos próprios, Vidro, Grafite e Neon. Dá para voltar aos antigos com um clique.
- **Mods:** instala, liga, desliga e ajusta mods do [Windhawk](https://windhawk.net), que é quem faz a mágica.

![Os três estilos de cursor](docs/cursores.png)

## Por que tudo é de vidro

Porque eu gosto. A inspiração é o material de vidro do iOS 27. Ele não é só um fundo borrado: um shader calcula a refração e a dispersão da luz sobre o seu papel de parede.

Ele também se adapta: mede o que está atrás e troca o texto entre claro e escuro, para dar para ler sobre qualquer fundo. Um controle em Aparência vai do mais transparente ao mais tingido.

## O que eu quero fazer depois

- [ ] Um mascote que faz mais coisas no computador, sempre pedindo antes
- [ ] Mais fundos animados, e o vidro acompanhando o movimento deles
- [ ] Widget do WhatsApp, com um botão de recolher para ninguém ler por cima do ombro
- [ ] Mais widgets
- [ ] Mais temas

Sem prazo. É um projeto de diversão, lembra?

## Quer rodar aí?

Você precisa de Windows 11, [Node.js](https://nodejs.org), [Rust](https://rustup.rs) e das ferramentas C++ do Visual Studio Build Tools. Depois:

```
npm install
npx tauri build --no-bundle
```

O programa sai em `src-tauri/target/release/mywindows.exe`. Os widgets do Claude precisam do [Claude Code](https://code.claude.com) instalado e com login feito, e a seção Mods, do Windhawk 2.0 ou mais novo.

### Voz (opcional)

A fala vira texto no seu próprio computador, com o [whisper.cpp](https://github.com/ggml-org/whisper.cpp). Baixe o `whisper-server` e um modelo, e crie `%APPDATA%\local.mywindows\voice.json`:

```json
{ "server": "C:/caminho/whisper-server.exe", "model": "C:/caminho/modelo.bin", "language": "pt" }
```

Ele foi feito para o meu computador e testado só nele. Se algo quebrar no seu, abra uma issue e me conte.

## Quer mexer?

É Tauri 2, com Rust por baixo e TypeScript puro na tela.

| Para criar | Onde |
|---|---|
| Widget | um arquivo em `src/widgets` e uma linha em `src/widgets/index.ts` |
| Item da ilha | uma entrada em `src/island/items.ts` e, se abrir algo, uma folha em `src/island/sheet.ts` |
| Fundo animado | uma entrada em `SCENES`, em `src-tauri/src/live.rs` |
| Tema | uma entrada em `src/themes/index.ts` e um CSS |
| Estilo de cursor | uma entrada em `styles`, em `src/cursors/index.ts` |
| Seção do painel | uma entrada em `sections`, em `src/panel/index.ts` |

## Seus dados

- Não coleto nada, e nem existe servidor para isso. Suas configurações ficam no seu PC, em `%APPDATA%\local.mywindows`.
- O widget de uso lê o login do Claude Code e o envia só à Anthropic, para consultar o limite. Esse endereço não é documentado, então pode parar de funcionar um dia.
- As perguntas ao Claude contam no limite do seu plano. Dentro do widget, ele só pesquisa na web, sem acesso aos seus arquivos.
- O áudio da voz é transcrito aí mesmo e descartado. Só o texto da pergunta vai para o Claude.
- A ilha lê as notificações do banco local do Windows, só para mostrar. Do teclado, ela repara apenas na tecla Windows apertada sozinha, e dá para desligar isso.
- Para a bandeja, a barra recebe os ícones que os programas mandam ao Windows e os repassa a ele. Para o coração, ela lê o nome do botão de salvar na janela do Spotify. Nada disso sai do computador.
- O clima vem do Open-Meteo, que recebe o que você digita na busca e a cidade escolhida.
- Mudar um mod sempre passa pela confirmação de administrador do Windows. O MyWindows em si nunca roda como administrador.
- Os preços vêm da API pública da Binance.
- Para se encaixar em um app, a ilha olha os pixels da faixa do topo da tela, e o vidro olha o que está atrás dele. Essas imagens ficam só na memória e são descartadas.
- O desenho da lixeira é baixado do GitHub uma vez.
- Os fundos vêm do GitHub e as fotos do Unsplash, só quando você abre a seção Fundo ou escolhe um. A página do fundo roda sem acesso à internet nem ao resto do app.

## Obra dos outros

Nada disto está neste repositório. O app baixa da página de cada autor, e a licença deles não permite uso comercial:

- O desenho da lixeira vem do [WinMac](https://github.com/Asteski/WinMac), de Asteski.
- O fundo de chuva é o [Rainy Window](https://github.com/rocksdanister/rain), de rocksdanister, sobre o Heartfelt, de Martijn Steinrucken.

As fotos de cidade são do [Unsplash](https://unsplash.com), de Himmel S, Valentin Beauvais, Steven Li, Nat e Natalya Letunova.

Projeto pessoal, sem vínculo com Anthropic, Apple, Microsoft, Binance ou Windhawk. Os mods são dos seus autores.
