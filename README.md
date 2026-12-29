# MyWindows

Widgets de vidro e personalização para o Windows 11, num app só. Feito com Tauri 2, Rust e TypeScript.

![Painel do MyWindows na seção de cursores](docs/cursores.png)

## O que tem

- **Widgets na área de trabalho:** ficam atrás das janelas. Cada um tem design, opções e material próprios, e dá para repetir o mesmo tipo.
  - **Uso do Claude:** limites de 5 horas e da semana, e tokens do mês neste computador.
  - **Criptomoedas:** preço ao vivo em real ou dólar, com gráfico de 24 horas.
  - **Perguntar ao Claude:** pergunta rápida com pesquisa na web. O botão de expandir abre a conversa no terminal ou no app do Claude.
- **Cursores:** estilos Vidro, Grafite e Neon, com volta aos cursores que você usava antes.
- **Vidro de verdade:** refração, dispersão e desfoque calculados por shader sobre o papel de parede.

![Widget Perguntar ao Claude](docs/perguntar.png)

## Compilar

Você precisa de Windows 11, [Node.js](https://nodejs.org), [Rust](https://rustup.rs) e das ferramentas C++ do Visual Studio Build Tools.

```
npm install
npx tauri build --no-bundle
```

O programa sai em `src-tauri/target/release/mywindows.exe`. Para os testes, rode `cargo test` em `src-tauri` depois de compilar.

Os widgets do Claude precisam do [Claude Code](https://code.claude.com) instalado e com login feito.

## Privacidade

- Não há servidor próprio nem coleta de dados. As configurações ficam em `%APPDATA%\local.mywindows`.
- O widget de uso lê o login do Claude Code e o envia só à Anthropic. Ele nunca é gravado pelo app nem chega à tela. O endereço consultado não é documentado e pode mudar.
- As perguntas passam pelo Claude Code e contam no limite do seu plano. Dentro do widget, o Claude só pesquisa na web, sem acesso a arquivos ou comandos.
- Os preços vêm da API pública da Binance.

## Estender

| Para criar | Onde |
|---|---|
| Widget | um arquivo em `src/widgets` e uma linha em `src/widgets/index.ts` |
| Tema | uma entrada em `src/themes/index.ts` e um CSS |
| Estilo de cursor | uma entrada em `styles`, em `src/cursors/index.ts` |
| Seção do painel | uma entrada em `sections`, em `src/panel/index.ts` |

Projeto independente, sem vínculo com Anthropic, Apple, Microsoft ou Binance.
