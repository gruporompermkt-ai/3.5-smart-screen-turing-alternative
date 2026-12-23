# Telinha

![Painel com CPU, placa de vídeo, memória, discos e rede](painel.png)

Monitor de recursos para a telinha USB Turing de 3,5" no Windows, escrito em Rust. Substitui o
UsbMonitor, o programa que vem com ela.

- Não instala driver: usa o driver serial que já vem no Windows (`usbser`).
- Não acessa a internet e não precisa de administrador.
- É leve: cerca de 0,02% de processador e 90 MB de memória em um Ryzen 7 5700X.
- Mudou a configuração, a telinha muda na hora.

> **English:** system monitor for the Turing 3.5" USB smart screen (`USB35INCHIPSV2`) on Windows,
> written in Rust. No extra driver, no internet access, no admin rights. The interface and the
> configuration file are in Portuguese. MIT licensed, commercial use included.

## Compatibilidade

| | |
|---|---|
| Telinha | Turing de 3,5" com o identificador `USB35INCHIPSV2` (USB `1A86:5722`) |
| Sistema | Windows de 64 bits (x86-64). Testado no Windows 11 |
| Placa de vídeo | NVIDIA. Sem uma, o cartão da GPU fica sem dados |

Telinhas de outros tamanhos ou marcas não são atendidas.

## Instalar

Instale o [Rust](https://rustup.rs) e o [Git](https://git-scm.com). No PowerShell:

```powershell
git clone https://github.com/gruporompermkt-ai/telinha
cd telinha
rustup toolchain install stable-x86_64-pc-windows-gnu --profile minimal
cargo +stable-x86_64-pc-windows-gnu build --release
```

Essa versão do Rust dispensa o Visual Studio, e foi com ela que o programa foi testado.

Copie o programa para uma pasta fixa:

```powershell
$pasta = "$env:USERPROFILE\Telinha"
New-Item -ItemType Directory -Force $pasta
Copy-Item target\release\telinha.exe, telinha.toml $pasta
```

Feche o UsbMonitor, porque só um programa por vez pode usar a telinha, e abra o `telinha.exe`.

### Abrir com o Windows

Na mesma janela do PowerShell:

```powershell
$acao = New-ScheduledTaskAction -Execute "$pasta\telinha.exe" -WorkingDirectory $pasta
$gatilho = New-ScheduledTaskTrigger -AtLogOn -User "$env:USERDOMAIN\$env:USERNAME"
$ajustes = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero)
Register-ScheduledTask -TaskName Telinha -Action $acao -Trigger $gatilho -Settings $ajustes
```

Se o UsbMonitor também abre com o Windows, desative-o em um PowerShell de administrador:

```powershell
Disable-ScheduledTask -TaskName UsbMonitor
```

Para desfazer, use `Unregister-ScheduledTask -TaskName Telinha` e, como administrador,
`Enable-ScheduledTask -TaskName UsbMonitor`.

### Atualizar

Use **Sair** no ícone, compile de novo e copie só o `telinha.exe`, para não perder a sua
configuração.

## Usar

O programa não tem janela: ele é um ícone perto do relógio, com **Editar configuração** e **Sair**.
Se o cabo da telinha for solto, ele reconecta sozinho.

| Comando | O que faz |
|---|---|
| `telinha.exe --teste` | mostra uma imagem de teste, para conferir cores e posição |
| `telinha.exe --imagem painel.png` | salva o painel em um PNG, sem usar a telinha |
| `telinha.exe --portas` | lista as portas seriais e indica qual é a telinha |

O `--teste` precisa da telinha livre: use **Sair** no ícone antes.

Se a imagem travar ou sair embaralhada, tire e recoloque o cabo USB.

## Personalizar

Clique em **Editar configuração**, mude o que quiser e salve. O [telinha.toml](telinha.toml) explica
cada opção: posição, brilho, cores, fontes, imagem de fundo, discos mostrados e limites de alerta.

Para mudar a disposição das informações, veja [src/panel.rs](src/panel.rs).

## De onde vêm os dados

| Dado | Fonte |
|---|---|
| CPU, discos e rede | contadores de desempenho do Windows |
| RAM | Windows |
| Placa de vídeo | biblioteca oficial da NVIDIA (`nvml.dll`), que vem com o driver dela |

**A temperatura do processador não aparece.** O Windows não a informa a programas comuns: é preciso
um driver de baixo nível, com administrador.

## Desenvolver

`cargo test` roda os testes. Eles usam uma telinha simulada, então não é preciso ter uma.

| Arquivo | O que tem |
|---|---|
| `src/lcd.rs` | comunicação com a telinha |
| `src/metrics.rs` | leitura dos recursos do PC |
| `src/panel.rs` | disposição do painel |
| `src/draw.rs` | formas, textos e gráficos |
| `src/tray.rs` | ícone perto do relógio |
| `src/config.rs` | leitura do `telinha.toml` |

## Licença

[MIT](LICENSE): use, modifique, distribua e venda à vontade, mantendo o aviso de autoria.

As bibliotecas usadas têm licenças próprias, que também permitem uso comercial. A `serialport` é
MPL-2.0: quem modificar os arquivos dela e distribuir o resultado precisa publicar essas mudanças.

## Créditos

O formato dos comandos da telinha foi documentado pelo projeto
[turing-smart-screen-python](https://github.com/mathoudebine/turing-smart-screen-python). O código
daqui é uma implementação própria.

Este projeto não tem ligação com a Turing nem com os fabricantes citados.
