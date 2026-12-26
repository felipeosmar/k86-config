# Configurador K86

Programa para configurar o teclado **K86** (89 teclas, telinha colorida e botão giratório) no **Linux, Windows e macOS**, pelo cabo USB ou pelo Bluetooth. Ele troca a luz, as teclas, as macros, a imagem da tela e os ajustes do teclado, sem precisar de conta, internet ou do programa original.

- **Autor:** Felipe Osmar de Aviz — [github.com/felipeosmar](https://github.com/felipeosmar)
- **Escrito em:** Rust, com interface [egui](https://github.com/emilk/egui)
- **Projeto independente, sem ligação com o fabricante do teclado.**

![Tela inicial](docs/telas/dispositivo.png)

## O que ele faz

| Área | O que dá para fazer |
|---|---|
| Teclas | Trocar o que cada tecla faz: outra tecla, atalho com Ctrl/Shift/Alt, controle de mídia, clique do mouse ou macro |
| Camada Fn | O mesmo, para quando a tecla Fn está segurada |
| Macros | Gravar sequências de teclas, cliques e movimentos do mouse |
| Iluminação | 21 efeitos com cor, brilho e velocidade; pintar cada tecla; luz que segue a música ou a cor da tela |
| Tela | Mandar uma imagem ou GIF para a telinha e acertar o relógio |
| Ajustes | Tempo de resposta das teclas, tempo para dormir sem fio e restaurar o padrão de fábrica |
| Perfis | Três perfis guardados no teclado (botões 1, 2 e 3 no alto) |
| Arquivo | Salvar e abrir toda a configuração num arquivo `.json` |
| Agentes de IA | Um agente de IA compatível com MCP pode fazer tudo isso por você |

## Instalação

### Baixar e compilar

Precisa do [Rust](https://rustup.rs) instalado.

```bash
git clone https://github.com/felipeosmar/k86-config.git
cd k86-config
cargo build --release
```

O programa fica em `target/release/k86-config` (no Windows, `k86-config.exe`).

No **Linux** (Debian/Ubuntu), instale antes as bibliotecas de sistema:

```bash
sudo apt install build-essential pkg-config libudev-dev libasound2-dev libxkbcommon-dev libgtk-3-dev
```

### Permissão no Linux (uma vez só)

O Linux só deixa programas comuns falarem com o teclado depois de uma regra de acesso. Rode:

```bash
sudo cp assets/70-k86-keyboard.rules /etc/udev/rules.d/
sudo udevadm control --reload && sudo udevadm trigger
```

Depois desconecte e reconecte o teclado. O mesmo comando aparece pronto para copiar na tela **Dispositivo**.

No **Windows** e no **macOS** não há passo extra: é só abrir o programa.

## Como usar

1. Ligue o teclado pelo **cabo USB** ou pareie pelo **Bluetooth**.
2. Abra o programa. Ele acha o teclado sozinho e lê a configuração atual.
3. Escolha o perfil (1, 2 ou 3) no alto da janela.
4. Mude o que quiser nas abas da esquerda.
5. Cada aba tem seu botão de gravar; **Gravar tudo no teclado** (no alto, à direita) manda tudo de uma vez.

Dicas:

- **Salvar arquivo** guarda a configuração inteira num `.json`; **Abrir arquivo** traz de volta. Bom para ter uma cópia antes de mexer.
- Sem teclado conectado, a aba Dispositivo avisa e o programa procura o teclado sozinho a cada 2 segundos.
- As fotos deste manual foram tiradas em modo demonstração (sem teclado), por isso aparece "Modo demonstração" no alto.
- O receptor sem fio de 2,4 GHz ainda não é suportado; use cabo ou Bluetooth.

### Dispositivo

Mostra o teclado encontrado e por onde ele está ligado (cabo ou Bluetooth), o comando de permissão do Linux e a configuração para agentes de IA.

![Dispositivo](docs/telas/dispositivo.png)

No fim da página fica o cartão **Sobre**, com autor, endereço do código e versão:

![Sobre](docs/telas/sobre.png)

### Teclas

Clique numa tecla do desenho, escolha a nova função embaixo (tecla ou combinação, multimídia, mouse, macro, atalhos, funções do teclado, sistema ou desativar) e aperte **Aplicar**. As teclas em verde já foram alteradas. **Restaurar esta tecla** volta só aquela tecla; **Restaurar todas as teclas** volta o perfil inteiro ao padrão. Se o perfil estiver com todas as teclas desligadas ou estragadas, aparece um aviso vermelho com o botão **Voltar este perfil ao padrão**.

![Teclas](docs/telas/teclas.png)

### Camada Fn

Funciona igual à aba Teclas, mas vale enquanto a tecla **Fn** está segurada (por exemplo, Fn + F1 para mídia).

![Camada Fn](docs/telas/fn.png)

### Macros

1. Escolha a macro na lista.
2. Clique em **● Gravar ações** e use o teclado e o mouse, ou monte passo a passo com **+ Tecla**, **+ Clique do mouse** e **+ Movimento do mouse**.
3. Clique em **Gravar macro no teclado**.
4. Na aba **Teclas**, escolha uma tecla e a categoria **Macro**.

![Macros](docs/telas/macros.png)

### Iluminação

Escolha um dos 21 efeitos e ajuste brilho, velocidade e cor. No efeito **Personalizado**, clique ou arraste sobre o desenho do teclado para pintar cada tecla e depois aperte **Gravar cores no teclado**.

Os efeitos **Segue a música** (a luz pula com o som do computador) e **Sombra de luz** (a luz copia a cor da tela do computador) precisam do programa aberto: aperte **Começar a enviar ao teclado**, e **Parar o envio** quando quiser parar.

![Iluminação](docs/telas/iluminacao.png)

### Tela

Clique em **🖼 Escolher imagem ou GIF…**, confira a prévia (240 × 135), escolha a posição (o teclado guarda até 5 imagens) e aperte **Enviar para a tela**. Pelo Bluetooth a imagem demora mais para chegar. Aqui também dá para acertar o relógio com o do computador e apagar as imagens guardadas no teclado.

![Tela](docs/telas/tela.png)

### Ajustes

- **Tempo de resposta das teclas (debounce):** menor = mais rápido; maior = evita letras repetidas sem querer.
- **Suspensão (modo sem fio):** quanto tempo parado até a luz apagar e o teclado dormir.
- **Restaurar padrão de fábrica:** volta tudo como saiu da caixa (pede confirmação).

![Ajustes](docs/telas/ajustes.png)

## Usar com agentes de IA (MCP)

O programa também é um servidor [MCP](https://modelcontextprotocol.io): um agente de IA (Claude Desktop, Claude Code, Cursor e outros) pode ler e mudar a luz, as teclas, as macros, a tela e os ajustes. Coloque isto na configuração de MCP do agente, trocando o caminho pelo do seu programa:

```json
{
  "mcpServers": {
    "teclado-k86": {
      "command": "/caminho/para/k86-config",
      "args": ["--mcp"]
    }
  }
}
```

São 21 ferramentas, entre elas `read_config`, `set_lighting`, `set_key`, `set_macro`, `screen_upload` e `save_config_file`. Restaurar o padrão de fábrica, apagar a tela e restaurar todas as teclas só acontecem com confirmação explícita.

Feche a janela do programa enquanto o agente usa o teclado: os dois esperam a vez um do outro, mas é mais simples deixar um só.

## Opções de linha de comando

| Opção | Para quê |
|---|---|
| `--mcp` | Roda como servidor MCP (sem janela) |
| `--probe` | Mostra no terminal o teclado encontrado e lê a configuração |
| `--screenshot arquivo.png --tab teclas` | Salva uma foto da aba (usado nesta documentação) |
| `--size 1360x860` | Tamanho da janela da foto |
| `--scroll-end` | Na foto, mostra o fim da página |

## Para quem quer entender o protocolo

O arquivo [MECHANICS.md](MECHANICS.md) descreve como o programa conversa com o teclado (comandos, formato das teclas, das macros e da imagem), de onde veio cada valor e o que foi conferido no teclado real. O mesmo conteúdo está em [mechanics.json](mechanics.json).

Para rodar os testes:

```bash
cargo test
```

## Limites desta versão

- Receptor sem fio de 2,4 GHz: ainda não suportado.
- Atualização de firmware, compartilhamento na nuvem, assistente de IA do programa original e clima ficaram de fora.
- Testado no Linux com o teclado real; Windows e macOS ainda não foram testados com o teclado.
- O efeito **cor da tela** no Linux precisa de sessão X11 (em sessão só Wayland não funciona).

## Autor

**Felipe Osmar de Aviz** — [github.com/felipeosmar](https://github.com/felipeosmar)

Projeto independente, sem ligação com o fabricante do teclado. Nomes e marcas citados pertencem aos seus donos.
