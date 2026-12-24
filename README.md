# Telinha

**Um painel vivo para a telinha USB Turing de 3,5" no Windows.** O céu acompanha o sol da sua
cidade, chove no vidro quando chove lá fora, e a tela muda sozinha quando você abre um jogo ou entra
em uma call do Discord.

![O mesmo painel ao amanhecer, ao meio-dia, no fim da tarde e à noite](imagens/dia.png)

Feito em Rust, em um só arquivo de 2 MB. Substitui o UsbMonitor, o programa que vem com a telinha, sem
instalar driver e sem precisar de administrador.

> **English:** a living dashboard for the Turing 3.5" USB smart screen (`USB35INCHIPSV2`) on Windows,
> written in Rust. The sky follows your local sun and weather, raindrops run down the glass when it
> rains outside, and screens switch by themselves for games and Discord calls. Everything is edited in
> a drag-and-drop page on localhost. No extra driver, no admin rights. The interface is in Portuguese.
> MIT licensed.

## O que ele faz

- **Céu vivo:** amanhecer, dia, pôr do sol, estrelas e a fase da lua, na hora certa da sua cidade.
- **Clima de verdade:** nuvens, neblina, neve, relâmpagos e gotas que escorrem e distorcem o fundo.
- **Vidro:** os blocos refratam o que está atrás deles, no estilo do Liquid Glass.
- **Telas que trocam sozinhas:** em um jogo ou vídeo em tela cheia, em uma call do Discord, com um
  programa aberto ou em um horário.
- **Dezenas de dados:** processador, placa de vídeo, memórias, discos, rede, clima, sol e lua.
- **Suas funções:** `gpu.watts / 1000 * 0,95` vira "custo por hora" e entra em qualquer bloco.
- **Suas fotos:** como fundo ou em um porta-retrato, com a luz mudando conforme o dia.

![Telas de exemplo: call do Discord, jogo, tudo do PC e previsão](imagens/telas.png)

## Instalar

1. Baixe o `Telinha-Instalador.exe` na página de
   [versões](https://github.com/gruporompermkt-ai/telinha/releases/latest).
2. Feche o UsbMonitor, porque só um programa por vez usa a telinha.
3. Abra o arquivo e clique em **Instalar**.

O programa não tem assinatura digital paga, então o Windows pode mostrar "O Windows protegeu o
computador". Se você baixou desta página, clique em **Mais informações** e em **Executar assim mesmo**.

Para remover, use **Configurações > Aplicativos > Aplicativos instalados > Telinha**.

### O que precisa

| | |
|---|---|
| Telinha | Turing de 3,5" com o identificador `USB35INCHIPSV2` (USB `1A86:5722`) |
| Sistema | Windows 10 ou 11 de 64 bits. Testado no Windows 11 |
| Placa de vídeo | NVIDIA. Sem uma, os dados de vídeo ficam vazios |

Telinhas de outros tamanhos ou marcas não são atendidas.

**A temperatura do processador não aparece.** O Windows não a informa a programas comuns: é preciso um
driver de baixo nível, com administrador.

## Personalizar

Clique no ícone da Telinha perto do relógio. O editor abre no navegador, e o que você muda aparece na
telinha na mesma hora.

![O editor, com a telinha no centro e a biblioteca de blocos ao lado](imagens/editor.png)

Arraste os blocos, puxe as bordas para mudar o tamanho e solte um dado em cima de um bloco para trocar
o que ele mostra. A barra de baixo mostra como a tela fica em outra hora ou com outro clima.

A página só funciona no próprio PC: ela não aceita conexões da rede nem pedidos de outros sites.

### Discord

O Discord só mostra a call a aplicativos cadastrados, então cada pessoa cria o seu. É grátis, leva uns
três minutos, e o editor mostra o passo a passo em **Discord**. O programa não lê mensagens.

## Internet e privacidade

- O clima vem da [Open-Meteo](https://open-meteo.com/) (CC BY 4.0). Só a posição aproximada da cidade
  é enviada, a cada 10 minutos. Sem cidade escolhida, nada é enviado.
- O nascer e o pôr do sol são calculados no próprio PC.
- As fotos de perfil da call vêm do Discord.
- Não há cadastro, propaganda nem coleta de dados.

> **Uso comercial:** o código é livre para isso, mas o serviço gratuito da Open-Meteo não. Quem usar a
> Telinha comercialmente precisa de um [plano deles](https://open-meteo.com/en/pricing) ou de ficar sem
> o clima.

## Versão 0.1, light

A primeira versão é um painel fixo, sem internet e configurado por um arquivo de texto. Continua no
ramo [`light`](https://github.com/gruporompermkt-ai/telinha/tree/light), como base para aparelhos
simples.

## Desenvolver

Instale o [Rust](https://rustup.rs). Esta versão dele dispensa o Visual Studio:

```powershell
rustup toolchain install stable-x86_64-pc-windows-gnu --profile minimal
cargo +stable-x86_64-pc-windows-gnu run -- --dados dados
```

A pasta depois de `--dados` guarda a configuração, sem mexer na versão instalada. Nessa versão de
desenvolvimento, a página é lida de `web/`: basta recarregar para ver uma mudança.

| Comando | O que faz |
|---|---|
| `cargo test` | roda os testes, com uma telinha e um Discord simulados |
| `cargo test editor_de_exemplo -- --ignored --nocapture` | abre o editor por um minuto, sem precisar de uma telinha |
| `cargo test desenha_as_imagens -- --ignored` | refaz as imagens desta página |

| Arquivo | O que tem |
|---|---|
| `src/lcd.rs` | comunicação com a telinha |
| `src/panel.rs`, `src/blocks.rs` | montagem da tela e desenho dos blocos |
| `src/sky.rs`, `src/glass.rs`, `src/rain.rs`, `src/effects.rs` | céu, vidro, gotas e relâmpagos |
| `src/sun.rs`, `src/weather.rs` | sol, lua e clima |
| `src/metrics.rs`, `src/data.rs`, `src/formula.rs` | leitura do PC, biblioteca de dados e funções |
| `src/discord.rs` | call do Discord |
| `src/draw.rs`, `src/glyphs.rs` | formas, textos e emojis |
| `src/server.rs`, `web/` | editor |
| `src/install.rs`, `src/tray.rs` | instalação e ícone perto do relógio |

O programa também aceita `--instalar` e `--desinstalar --sim`, que não perguntam nada.

## Licença

[MIT](LICENSE): use, modifique, distribua e venda à vontade, mantendo o aviso de autoria.

As bibliotecas usadas têm [licenças próprias](LICENCAS.txt), que também permitem uso comercial. A
`serialport` é MPL-2.0: quem modificar os arquivos dela e distribuir o resultado precisa publicar essas mudanças.

## Créditos

O formato dos comandos da telinha foi documentado pelo projeto
[turing-smart-screen-python](https://github.com/mathoudebine/turing-smart-screen-python). O código daqui
é uma implementação própria. Este projeto não tem ligação com a Turing, a Apple, o Discord nem com os
outros fabricantes citados.
