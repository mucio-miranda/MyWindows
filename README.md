# MyWindows

Eu só queria dois widgets para a minha área de trabalho: um com o preço do bitcoin e outro mostrando quanto do meu limite do Claude eu já tinha gastado.

Achei alguns prontos, mas cada um era um app separado, com uma cara diferente. Aí veio a pergunta perigosa: "e se eu fizesse o meu?"

Este é o resultado: um projeto por diversão, sem nenhuma intenção comercial, para deixar o meu Windows com a minha cara. Se servir para deixar o seu com a sua, melhor ainda.

![Painel do MyWindows na seção de cursores](docs/cursores.png)

## O que ele já faz

- **Uso do Claude:** quanto já foi do limite de 5 horas e da semana, e os tokens do mês. Para eu parar de descobrir que acabou só quando acaba.
- **Criptomoedas:** preço ao vivo, em real ou dólar. Olhar não faz subir, já testei.
- **Perguntar ao Claude:** uma barrinha para perguntas rápidas. Se a conversa render, um botão abre a sessão completa.
- **Relógio:** de ponteiros ou digital, com fuso de outras cidades. Sim, o Windows já tem um. Este é mais bonito.
- **Cursores:** três estilos próprios, Vidro, Grafite e Neon. Dá para voltar aos antigos com um clique.

Cada widget tem os próprios ajustes, e dá para ter vários do mesmo tipo.

![Widget Perguntar ao Claude](docs/perguntar.png)

## Por que tudo é de vidro

Porque eu gosto. A inspiração é o material de vidro do iOS 27. Ele não é só um fundo borrado: um shader calcula a refração e a dispersão da luz sobre o seu papel de parede.

## O que eu quero fazer depois

- [ ] Papel de parede animado, com o vidro acompanhando o movimento
- [ ] Mais widgets
- [ ] Mais temas

Sem prazo. É um projeto de diversão, lembra?

## Quer rodar aí?

Você precisa de Windows 11, [Node.js](https://nodejs.org), [Rust](https://rustup.rs) e das ferramentas C++ do Visual Studio Build Tools. Depois:

```
npm install
npx tauri build --no-bundle
```

O programa sai em `src-tauri/target/release/mywindows.exe`. Os widgets do Claude precisam do [Claude Code](https://code.claude.com) instalado e com login feito.

Ele foi feito para o meu computador e testado só nele. Se algo quebrar no seu, abra uma issue e me conte.

## Quer mexer?

É Tauri 2, com Rust por baixo e TypeScript puro na tela.

| Para criar | Onde |
|---|---|
| Widget | um arquivo em `src/widgets` e uma linha em `src/widgets/index.ts` |
| Tema | uma entrada em `src/themes/index.ts` e um CSS |
| Estilo de cursor | uma entrada em `styles`, em `src/cursors/index.ts` |
| Seção do painel | uma entrada em `sections`, em `src/panel/index.ts` |

## Seus dados

- Não coleto nada, e nem existe servidor para isso. Suas configurações ficam no seu PC, em `%APPDATA%\local.mywindows`.
- O widget de uso lê o login do Claude Code e o envia só à Anthropic, para consultar o limite. Esse endereço não é documentado, então pode parar de funcionar um dia.
- As perguntas ao Claude contam no limite do seu plano. Dentro do widget, ele só pesquisa na web, sem acesso aos seus arquivos.
- Os preços vêm da API pública da Binance.

Projeto pessoal, sem vínculo com Anthropic, Apple, Microsoft ou Binance.
