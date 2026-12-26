# K86 — ficha técnica do protocolo (fonte das regras do app)

O alvo `ATTACK SHARK K86 SOFT.exe` é só um instalador NSIS. Dentro dele está um app
Electron ("Attack Shark Driver v4" 3.1.12). Os pacotes de configuração (teclas, luz, macros,
tela) são montados em **JavaScript** (pasta `resources/app/dist/js`) e entregues ao programa
nativo `resources/app/iot_driver.exe` (Rust, PE 32 bits, sha256 `ef43fd46…`), que fala com o USB.
O `iot_driver.exe` foi descompilado (Ghidra, modo Deep): é ele que encontra o teclado, envia e lê
os relatórios HID e gera sozinho os pacotes **ao vivo** dos efeitos "Segue a música" e
"Sombra de luz" (cor da tela). As regras vindas dele citam o **endereço da função**; as vindas
do JS citam arquivo + classe/método.

Evidências: `ev_3a6539…` (index restaurado), `ev_6c876d…` (classes do teclado),
`ev_30ed0c…` (leitura real do teclado da pessoa); pseudocódigo das funções nativas abaixo
(alvo `t_ef43fd46fe8f`).

## Identificação

| Item | Valor | Fonte |
|---|---|---|
| Modelo do usuário | id 1168, `yc3121_sg8967_3m_soc`, layout `Common89_SG8967_v2` | index.js lista de dispositivos; leitura real 0x8F → 0x0490 |
| VID / PID | 0x3151 / 0x4015 (variante yc3123: 0x5002, id 2730) | index.js lista `$_` |
| Interface | usage page 0xFFFF, usage 2, relatório de *feature* id 0, 64 bytes | `$_`, descritor HID lido (`06 ff ff 09 02 … 95 40 … b1 02`) |
| Classe | `Yc3121_sg8967_3m_soc` → `CommonKbYc500 (H)` → `X` → `K` | b74085e4.js, 438d24dc.js |
| Perfis | 3 (0..2) | campo `layer:3` |
| Tela | 240×135, modo "16" (RGB565), data/hora: sim, camadas 1..5 | campo `other.screen` |

## Transporte

- Envio: `send_feature_report([0x00] + 64 bytes)`; leitura: `get_feature_report` (65 bytes, descarta o 1º = id do relatório). Fonte: `GT.setFeature/getFeature` (index.js).
- Pacote menor que 8 bytes é completado com zeros até 8 (e até 64 no envio).
- Checksum **Bit7**: `byte[7] = 255 - (soma(byte[0..6]) & 255)`. **Bit8**: `byte[8] = 255 - (soma(byte[0..7]) & 255)` (só o comando de LED usa Bit8). Fonte: `iA.sendFeature`.
- Pausas: 10 ms antes de cada envio e cada leitura; 500 ms depois de cada gravação (`defaultVendorSleepTime = 500`, classe K); 4 s depois de restaurar padrão.

## Comandos (variante yc3121)

| Função | Gravar | Ler | Formato | Fonte |
|---|---|---|---|---|
| ID do dispositivo | — | 0x8F | u32 LE no byte 1 | `iA.getCommonDeviceId` |
| Versão firmware | — | 0x80 | `b[2]<<8 \| b[1]` | `K.getUSBVersion` |
| Versão da tela | — | 0xAD | u16 LE b1 (tela), b3 (flash) | `H.getOledVersion` |
| Perfil ativo | 5 `[5,p]` | 0x85 → b[1] | | `K.setCurrentProfile` |
| Debounce | 17 `[17,0,v]` | 0x91 → b[2] | 1..10 | `K.setDeBounce`, UI `deBounceUI` padrão 1..10 |
| Suspensão | 18: LE16 em b8 (BT), b10 (2.4G), b12 (profundo BT), b14 (profundo 2.4G) | 0x92: LE16 em b1,b3,b5,b7 | segundos | `X.setSleepTime/getSleepTime` |
| Iluminação | 7 (Bit8) `[7,efeito,5-vel,brilho,opção<<4\|modo,R,G,B]` | 0x87 | modo 8=colorido, 7=cor única, 0..6=cor predefinida | `H.setLightSetting/getLightSetting` |
| Cores por tecla | 12 `[12,0,384&255,384>>8,bloco]`+56 B, 7 blocos | 0x8C `[140,0,pág]` 6×64 B | RGB por posição da matriz | `K._setLightPic/_getLightPic` |
| Mapa de teclas | 9 `[9,perfil,248,1,bloco]`+56 B, 9 blocos | 0x89 `[137,perfil,pág]` 8×64 B | 128 posições × 4 bytes | `K._setKeyConfig/_getKeyMatrix` |
| Camada Fn | 16 `[16,perfil,248,1,bloco]`+56 B, 9 blocos | 0x90 `[144,perfil,pág]` 8×64 B | igual | `K._setFnKeyConfig` |
| Macro | **22** `[22,idx,bloco,56,último]`+56 B (só blocos não vazios, máx. 5) | 0x8B `[139,idx,pág]` 4×64 B | ver abaixo | `H.FEA_CMD_SET_MACRO=22`, `K.getMacro` |
| Restaurar padrão | 2 | — | espera 4 s | `K.reset` |
| Tela: preparar | — | 165 (ver abaixo), repete até `b[1]==1` (10×100 ms) | | `H.getTFTLCDDataRGBImg` |
| Tela: dados | 37 `[37,quadro,nºquadros,atraso,bloco lo,bloco hi,tamanho]`+56 B | | | `H.setTFTLCDDataRGBImg` |
| Tela: relógio | 40: b8=ano>>8, b9=ano&255, b10 mês, b11 dia, b12 h, b13 min, b14 s | | | `H.setOLEDClock` |
| Tela: apagar | — | 172 → resposta `[172,170,170,85,85]` | ~55 s | `H.setFlashChipErase` |

### Efeitos de luz (lista `Be`, ids do firmware `H.LightList`)
Onda 4 (opções direita/esquerda/baixo/cima), Ondulação 5, Luz estelar 6, Fluxo 7 (Z / circular),
Sombra 8, Onda de montanha 9, Senoide 10, Primavera de cores 11 (para fora/para dentro),
Rastro de neve 19, Onda floral 12 (direita/esquerda), Laser 14, Onda circular 15
(anti-horário/horário), Cruz colorida 16, Neve 17, Meteoro 18, Sempre aceso 1, Respiração 2,
Ciclo de cores 3 (sem cor), Personalizado 13 (3 padrões, envia RGB 0,200,200), Segue a música 22
(vertical/separado/cruzado), Sombra de luz 21 (byte de modo = 0).
Brilho 0..4, velocidade 0..4 (byte = 5 − velocidade), branco é enviado como 0xFAFFFA.
Cores predefinidas (nibble 0..6): vermelho FF0000, laranja FF8000, amarelo FFFF00, verde 00FF00,
ciano 00FFFF, azul 0000FF, roxo FF00FF (`X.COMMONCOLOR`).

### Código de 4 bytes de cada tecla (`Zi.configToMatrix`)
- Tecla/combinação: `[0, mod, tecla, tecla2]` (códigos HID; `mod` também é código HID 224..231).
- Desativada: `[0,0,0,0]`.
- Mouse: `[1,0,240..248,x]` (240 esq., 241 dir., 242 meio, 243 voltar, 244 avançar, 245 rolagem ±).
- Multimídia: `[3,0,uso_lo,uso_hi]` (ex.: mudo 226, vol− 234, vol+ 233, play 205…).
- Sistema: `[2,0,129..131,0]`. Fn: `[10,1,0,0]`. Macro: `[9, modo, índice, 0]` (modo 0 = repetir N vezes, 1 = liga/desliga, 2 = enquanto segurar).

### Macro (`Ca.macroEventToByte`, `K.buffToMacroEvents`)
Buffer de 256 bytes: `[repetições lo, hi]` + eventos. Tecla/botão: `[código, atraso≤127 ? atraso|0x80(se pressionar) : 0x80/0x00, (se >127) atraso lo, hi]`.
Botão do mouse usa código 240..244. Movimento: `[249, atraso≤127?atraso:0, dx, dy, (lo, hi)]`.
Máx. 50 macros (`maxMacro = 50`). Atraso mínimo usado pelo app: 1 ms (atraso 0 quebraria a leitura — decisão do app).

### Imagem da tela (`ri.*`)
Imagem encaixada (proporção mantida, centralizada) em 240×135; recorta-se a caixa dos pixels não pretos;
pixels em ordem **coluna por coluna** (x, depois y); cada pixel RGB565 em big-endian.
Pacote "preparar" (165): b1 quadro, b2 nº quadros, b3 atraso, b4..5 tamanho (lo/hi), b8..11 esquerda/topo/direita/baixo (lo), b12..15 (hi), b16..17 tamanho (bytes altos), b18 = 0.
Imagem estática: 1 quadro, `quadro` = camada (0..4). GIF: quadros 0..n−1, atraso padrão 50.
Só funciona com cabo (o original bloqueia 2.4G/Bluetooth).

## Programa nativo `iot_driver.exe` (descompilado)

Pseudocódigo (Ghidra) guardado como evidência: `sub_5ae910` ev_15a5ad…, `sub_5366e0` ev_0714b7…,
`FUN_005a97b0` ev_67da68…, `sub_5a8a10` ev_c06b8d…, `sub_5a8cf0` ev_b0c887…, `hid_send_feature_report` ev_5f2887…,
`sub_54c520` ev_6ef504…, `sub_562d10` ev_a11f2b…, `sub_5640c0` ev_8d8dc8…, `sub_4f5330` ev_9ff74b…,
`sub_5a1d70` ev_9fb1aa…, `sub_5b2860` ev_814666…, `sub_6ef790` ev_922e08…, `sub_5638f0` ev_b10d45…,
`sub_5633b0` ev_95d1ff…, `sub_5b01d0` ev_1e1901…, `sub_6f1350` ev_ca0e04…, `sub_5a3560` ev_e01122…, tabela `0x8ea794` ev_c424c7…. Desconhecidos abertos: `unk_2a06aa…` (formato das barras).

### Encontrar o teclado e transporte
| Regra | Valor | Função / dado |
|---|---|---|
| Tabela de aparelhos aceitos | K86: `{vid 0x3151, pid 0x4015, usage 0x2, usage_page 0xFFFF, interface_number 2}`; 0x4017 = receptor (`dongle_common`); 0x4012/0x4013 = Bluetooth (usage 0x202, page 0xFF66/0xFF55, interface −1) | tabela em `0x8d996c`, lida por `sub_5366e0` (campos `usage`, `usage_page`, `interface_number`) |
| Regra de escolha da interface | lista normal: vid, pid, usage, usage page **e** número da interface têm de bater; Bluetooth não confere a interface | `sub_5ae910` (src/dj_hid_device/dj_hid/mod.rs), leitura dos campos do `hid_device_info` em +0x3c vid, +0x3e pid, +0x42/+0x44 usage page/usage, +0x38 interface |
| Envio | `[0x00 id do relatório] + pacote`, completado com zeros até o tamanho do relatório, sob uma trava | `sub_5a8a10` → `sub_702c20` → `hid_send_feature_report` `0x8b0b60` (HidD_SetFeature) |
| Leitura | 65 bytes (0x41), descarta o 1º | `sub_5a8cf0` → `sub_702ce0` → `hid_get_feature_report` `0x8b00d0` |
| Tabela de comandos | GET_REV 0x80, GET_INFOR 0x8F, SET_RESERT 0x02, SET/GET_PROFILE 05/85, SET/GET_LEDPARAM 07/87, SET/GET_KEYMATRIX 09/89, SET/GET_MACRO 0B/8B, SET/GET_USERPIC 0C/8C, **SET_AUDIO 0x0D**, **SET_WINDOS 0x0E** | `CMDList` em `0x8e50b0`, lida por `sub_54c520` (src/dj_dev_api/cmd_list.rs) |

O app usa a mesma regra de 5 campos como 1ª escolha (`hid::find`) e só cai nas folgas
(interface sem número no macOS; usage page 0 no hidraw do Linux) se ela não achar nada.
Conferido no teclado real: continua encontrando a interface 2.

### Qual efeito liga o envio ao vivo
| Efeito no teclado | Modo | Fonte |
|---|---|---|
| 20 ("Segue a música 3") | música (Music1) | `sub_5640c0`: índice = efeito − 0x14 na tabela `0x8e628c` = (0, 2, 1) |
| 21 ("Sombra de luz") | cor da tela | idem |
| 22 ("Segue a música") | música (Music2) | idem |
| qualquer outro | para o envio | idem (valor 3 = Other) |

O efeito atual é lido com GET_LEDPARAM 0x87 (`0x562bb0`/`0x562d10`, entrada +0x3c da tabela de
funções do aparelho em `0x8d22b0`). O app liga o envio só quando a pessoa aperta
**"Começar a enviar ao teclado"** (o original liga sozinho) e para quando o efeito muda.

### Segue a música (som → 32 barras)
| Passo | Valor | Função / constante |
|---|---|---|
| Ritmo | um pacote a cada **20 ms** | laço `sub_4f5330` (espera de 20 000 000 ns) |
| Amostras guardadas | anel de **2048** amostras | `sub_5a1d70` (0x800) |
| Amostras analisadas | as últimas **1024** | `sub_5b2860` (src/dj_sound/mod.rs) |
| Janela | Hann: w(i) = 0,5·(1 − cos(2π·i/N)) | `sub_6ef790` (1,0 em `0x8d0598`, 0,5 em `0x8e12a4`, 2π em `0x94fc6c`) |
| Espectro | FFT, magnitude ÷ **N** (N = 1024 amostras; 1,0 se N = 0), todas as frequências | `sub_6f1350` (spectrum-analyzer 1.4) chamada em `0x5b2abe` com a escala `divide_by_N`: tabela `0x8ea794` → `sub_5a3560` (valor ÷ campo +0x10 = número de amostras) |
| Barras | as **32** primeiras posições do espectro | `sub_5b2860` (min(len, 32)); vetor de 32 criado em `sub_5a1d70` |
| Ganho | magnitude × **5000** | constante f32 `0x8e8cd8` |
| Queda | nível = max(novo, anterior × **0,84**) | constante `0x8e8cd0` |
| Byte enviado | arredonda(nível × **6** / **200**); ≥ 6 vira 6 | `0x8e6360` = 6, `0x8e6368` = 200, teto 255 em `0x8e6340` |
| Pacote | `[0x0D, 0,0,0,0,0,0,0, 32 barras]` — **sem checksum** (os comandos do JS levam checksum no byte 7; estes não) | `sub_5638f0` (ramo do aparelho com byte +0x26 = 2; 1º byte = comando da CMDList, 7 zeros copiados de `0x8e6204`, conferidos) |

**Incerto:** `sub_5638f0` tem outro formato (barras empacotadas 2 por byte:
`buf[k] = d[2k−1] << 4 | d[2k−2]`, 30 bytes) para aparelhos cujo byte +0x26 ≠ 2. Esse byte vem da
tabela de aparelhos (`FUN_005a97b0`); para o K86 a entrada não traz os campos `ble`/`dongle_common`
e foi lido como 2, então o app usa o formato com 7 zeros. Não foi conferido no teclado.

**Estimado:** como o original junta os canais (esquerdo/direito) num só não foi lido; o app tira a média.
No Windows o app escuta o que sai nos alto-falantes (como o original); no Linux e macOS escuta a
entrada de som padrão.

### Sombra de luz (cor da tela)
| Passo | Valor | Função / constante |
|---|---|---|
| Ritmo | um pacote a cada **30 ms**; depois de falha ao ler a tela, nova tentativa em **300 ms** | laço `sub_4f5170`; `0x5af170` |
| Área lida | m = min(L, A); quadrado de lado m − **100**, começando em ((L − m + 100)/2, (A − m + 100)/2) | `sub_5b01d0` (src/dj_screen/mod.rs) |
| Quatro linhas de pixels | diagonal; a mesma diagonal espelhada (índice L·A − 1 − i); a coluna do meio; a linha do meio (índice L·A/2 + x0 + i) | `sub_5b01d0` |
| Cor de cada linha | soma de R, G, B ÷ comprimento, limitada a 255, truncada | `sub_5b01d0` (teto em `0x8e6318`) |
| Cor final | (c1 + c2 + c3 + c4) >> 2 | `sub_5b01d0` |
| Pacote | `[0x0E, R, G, B, 0…]` (sem checksum) | `sub_5632c0`/`sub_5633b0` |

No Linux a tela é lida pelo X11 (em sessão só Wayland não funciona nesta versão); no Windows e
macOS pela biblioteca xcap (monitor principal).

## Bluetooth (descompilado e conferido no teclado real)

O original configura pelo Bluetooth tudo o que configura pelo cabo, menos atualização de firmware
e calibração de teclas. Os pacotes de comando (seção acima) são os mesmos; só muda o transporte.

| Regra | Valor | Fonte |
|---|---|---|
| Aparelhos | VID 0x3151 com usage 0x0202 e um destes pares PID/usage page: 5027/FF55, 5004/FF55, 4037/FF55, 4013/FF55, **4012/FF66** (o K86), 402C/FF55, 401C/FF55, 401D/FF66, 401F/FF55, 4020/FF66, 4023/FF55, 4024/FF66, 4028/FF55, 503C/FF55, 5051/FF55 | lista `ch` do index.js (`ble:!0`); descritor lido: usage page 0xFF66, usage 0x202, relatório id 6, 65 bytes |
| Envio | relatório de saída `[0x06, 0x55, pacote de 64 bytes]` (`hid_write`) | `sub_558da0` (põe o id 6; `hid_write` em 0x702a60), `sub_55ea30` (põe o 0x55) |
| Resposta | relatório de entrada `[0x06, 0x55, resposta de 64 bytes]`, esperado a cada 10 ms por até 50 vezes (≈ 0,5 s); medido: 30–60 ms | `sub_559180`, leitor `sub_5a0760` (66 bytes, ignora quadros zerados) |
| Teclado dormindo | `[0x06, 0x88, eco do pedido]` → o app tenta de novo a cada 100 ms, até 15 vezes, e depois diz para apertar uma tecla | `sub_55ec90` ("ble is sleeping!"); espera do original `sub_55c940` (15 × 100 ms, comando 0xFB em 0x8e5964, via `sub_55b460`) |
| Aviso de gravação | `[0x06, 'f', 0x0F, 1, 0]` = gravando, `[0x06, 'f', 0x0F, 0, 0]` = pronto. O app espera o "pronto" depois de cada gravação (até 3 s, **estimado**); se o "gravando" não chega em 250 ms, segue | tabela de saltos em 0x5a1cec, byte 0x0F → 0x5a0e59 (1 → estado 3, 0 → estado 4); medido: "gravando" em 60–105 ms, "pronto" em 1,05–1,10 s |
| Sem resposta | logo depois de gravar, um pedido pode ficar sem resposta: o app reenvia até 4 vezes (**estimado**) | medido no teclado real |
| Linux | o hidraw do Bluetooth fica sob `0005:3151:<pid>`; regra udev `KERNELS=="0005:3151:*"` (instalada com o consentimento da pessoa) | `assets/70-k86-keyboard.rules` |

Conferido no teclado real pelo Bluetooth (hidraw `0005:3151:4012`):
- leituras (id, firmware, tela, luz, debounce, suspensão, matriz, camada Fn, macros) iguais, byte a byte, às do cabo;
- gravação da luz (brilho −1, conferido e restaurado: teste `led_roundtrip_on_real_keyboard`);
- gravação da matriz em 9 blocos (duas teclas trocadas, conferidas e restauradas: teste `matrix_rewrite_on_real_keyboard`).

## Servidor MCP para agentes de IA (`k86-config --mcp`)

O mesmo programa, aberto com `--mcp`, vira um servidor MCP (Model Context Protocol) pela entrada e
saída padrão: JSON-RPC 2.0, uma mensagem por linha. As versões aceitas são 2025-06-18, 2025-03-26 e
2024-11-05; fonte: a especificação MCP, transporte "stdio". Ele usa o mesmo trabalhador da janela
(`device::Worker`), então pacotes, pausas, regras do Bluetooth e ordem das gravações são os mesmos.

| Ferramenta | O que faz |
|---|---|
| keyboard_status, read_config, list_keys | conectar, ler tudo, ação de cada tecla |
| list_lighting_effects, list_key_actions | catálogos de efeitos e de ações de tecla (os nomes aceitos) |
| set_profile, set_lighting (só os campos dados mudam), set_key, set_macro (eventos ou texto), set_key_colors, set_debounce, set_sleep_times | gravações iguais às da janela |
| restore_default_keys, screen_erase, factory_reset | só com `confirm: true` |
| screen_upload, screen_sync_clock | imagem/GIF para a tela; relógio |
| live_start, live_stop | envio ao vivo (som/cor da tela); troca o efeito de luz se preciso; para quando o servidor fecha |
| save_config_file (não sobrescreve sem `overwrite: true`), load_config_file | arquivos .json no formato da janela |

Regras:
- Gravações de camada inteira usam a última leitura se ela tiver menos de 30 s (**estimado**); senão, leem o teclado de novo antes.
- A hora dessa leitura não é renovada pelas gravações do próprio servidor. Assim, mudanças feitas no teclado (teclas Fn) não são desfeitas por uma leitura velha.
- Ctrl, Shift e Alt existem dos dois lados. Nas respostas aparecem como "Shift (ShiftLeft)"; nos pedidos, só o rótulo "Shift" é recusado e é preciso usar o código.
- **Um programa por vez.** Pelo Bluetooth, cada programa aberto recebe também as respostas pedidas pelo outro; pelo cabo, a resposta fica num lugar só.
  - Visto no teclado real: com a janela aberta junto do servidor MCP, as leituras se misturaram (duas leituras seguidas, sem nada gravando, contaram 0 e 16 macros).
  - Por isso, cada conversa com o teclado (conectar, ler, gravar, cada pacote ao vivo, `--probe`) trava o arquivo `k86-config.lock` na pasta temporária.
  - Quem chega depois espera a vez. O sistema solta a trava se o programa fechar. Teste: `device_lock_makes_the_second_user_wait`.
- Conferido pelo **Bluetooth**, no Linux, com o PID 0x4013 (outro canal Bluetooth do mesmo teclado; está na lista do original):
  - `keyboard_status` e `read_config`;
  - `set_lighting`: brilho 4 → 3 → 4, sem mudar a cor escolhida pela pessoa;
  - `set_key`: Q desativada e depois volta ao padrão, conferida;
  - três `--probe` rodando ao mesmo tempo leram valores coerentes, esperando a trava.
- Se a espera de um trabalho acaba antes do fim, a resposta que chega depois vira um aviso e não é tomada como resposta do pedido seguinte.
- Prazos de espera (**estimados**): conectar 15 s; gravar 90 s; ler e apagar a tela 120 s; enviar imagem ou arquivo 15 min.
- Conferido no teclado real pelo cabo USB, no Linux. Foram usados:
  - `initialize` e `tools/list` (21 ferramentas);
  - `keyboard_status`, `read_config`, `list_keys` e `list_key_actions`;
  - `set_lighting`: brilho 4 → 3, conferido e restaurado para 4;
  - `save_config_file` (com a recusa de sobrescrever);
  - recusas de argumentos inválidos e de `screen_erase` sem confirmação.

## Respostas fora de ordem (teclas trocadas) — conferido no teclado real
- O que se viu em 2026-12-26, lendo pelo cabo:
  - A camada principal do perfil 2 tinha, nas páginas 0–2, as respostas de luz (0x87), debounce (0x91) e suspensão (0x92). As páginas 0–4 de verdade vinham deslocadas logo depois.
  - A camada Fn do perfil 1 estava deslocada da mesma forma: as páginas 5–7 da camada principal vinham antes das páginas 0–3 da Fn.
- Causa: leituras pelo Bluetooth aceitaram respostas atrasadas de outros pedidos (antes da trava entre programas e com pedidos repetidos), e a camada assim lida foi gravada de volta.
- Correção no app:
  - Respostas que repetem o comando (0x80, 0x85, 0x87, 0x8F, 0x91, 0x92, 0xAD; conferido pelo cabo) só valem para o próprio pedido.
  - Uma cópia de uma resposta recente nunca vale para outro pedido (`hid::is_stale`).
  - Uma página de teclas com tipo de ação ≥ 0x20 é lida de novo (`key_page_ok`), e uma camada assim nunca é gravada.
  - A aba Teclas e o MCP avisam e oferecem restaurar.
- Visto no teclado real: a gravação da camada principal só vale para o **perfil ativo**. Gravar o perfil 3 com o 2 ativo foi ignorado; com o 3 ativo, gravou. A camada Fn de um perfil não ativo gravou. O app sempre grava o perfil ativo.
- Restaurado ao padrão de fábrica (com cópia guardada antes): teclas dos perfis 2 e 3 e camada Fn dos perfis 1 e 3. Leitura final: os 3 perfis e as 2 camadas iguais ao padrão; o perfil ativo continua o 2.

## Perfil com todas as teclas desativadas
Visto no teclado real: o perfil 3 tinha todas as teclas da camada principal zeradas.
- Agora a aba Teclas (e a camada Fn) avisa quando a camada lida está toda zerada e oferece "Voltar este perfil ao padrão", que pede confirmação antes.
- `read_config` no MCP devolve um `aviso` nesse caso.
- Nada é gravado sozinho.

## Fora desta versão (decisão da pessoa)
Atualização de firmware, compartilhamento em nuvem, IA, clima.

## Ainda desconhecido
- Envio ao vivo (música e cor da tela) e envio de imagens à tela: decodificados e implementados, mas **não testados no teclado** (nem pelo cabo nem pelo Bluetooth). Formato das barras (com 7 zeros ou empacotado) e a mistura dos canais de som: ver acima.
- Byte de opções 0x86 (luz liga/desliga, trava do Win) lê 0x12 com a luz acesa: significado incerto, não exposto.
- A matriz de teclas lida do teclado difere da tabela de fábrica em 50 posições (Vol−, Mudo, Vol+ e outras lidas como 0 = "Desativada"), pelo cabo e pelo Bluetooth, embora a pessoa diga que não mudou teclas. Antes (evidência `ev_b3484f…`) as duas eram iguais.
- Limite de quadros do GIF: **estimado** em 100 (memória de 7 MB ÷ 64.800 bytes por quadro ≈ 110).

## Onde cada regra vive no app
- `src/protocol.rs`: todos os pacotes, checksums, efeitos, macros e o formato da tela (com testes).
- `src/hid.rs`: escolha da interface pela regra de `sub_5ae910` (cabo antes do Bluetooth); envio/leitura de 65 bytes, pausas de 10 ms e 500 ms, envio rápido de 1 ms para a tela; transporte Bluetooth (relatório 6, prefixo 0x55, teclado dormindo, aviso de gravação).
- `src/device.rs`: ordem das operações igual ao original (macro antes da matriz, "preparar" da tela com até 10 novas tentativas de 100 ms, GIF com uma caixa só para todos os quadros, espera de 4 s após restaurar).
- `src/live.rs`: envio ao vivo — janela de Hann, FFT, 32 barras, ganho 5000, queda 0,84, bytes 0..6; cor da tela pelas 4 linhas (com testes).
- `src/device.rs` (`LiveState`): o laço de 20 ms / 30 ms e a nova tentativa de 300 ms.
- `src/mcp.rs`: servidor MCP (`--mcp`) com as 21 ferramentas, as confirmações e os testes do protocolo.
- `src/screen.rs`: encaixe, caixa dos pixels não pretos e RGB565 coluna por coluna.
- Tabelas de fábrica e desenho: `src/layout_data.rs` (gerado do JS original).

## Conferido no teclado real (somente leitura)
`k86-config --probe` (evidência `ev_b3484f…`): id 1168, firmware 1.14, tela 1.06, Respiração/brilho 4/velocidade 3/colorido,
debounce 3, suspensão 180/180/1620/1620 s. Na primeira leitura a matriz e a camada Fn eram idênticas às tabelas
de fábrica; numa leitura posterior a matriz diferia em 50 posições (ver "Ainda desconhecido").
Gravações feitas no teclado (com permissão da pessoa): só as de teste da seção Bluetooth, todas restauradas.

## Limites desta versão
- Envio ao vivo não testado no teclado; Windows e macOS não testados; leitura da tela no Linux só com X11.
- Configuração pelo **cabo USB** ou pelo **Bluetooth** (Bluetooth testado só no Linux). O receptor 2.4G (PID 0x4017, usage page 0xFFFE) passa por outra camada do
  original ("dongle_common") que não foi decodificada; o app diz isso claramente quando não acha o teclado.
- Macro com movimento do mouse: o original grava o atraso curto como o próprio valor, mas ao ler divide por 2
  (`s[1] >> 1` em `K.buffToMacroEvents`). O app copia as duas coisas exatamente (teste `mouse_move_matches_original_encoder`).
- Tempo entre quadros do GIF: campo 0..255, padrão 50, igual ao original (unidade não informada pelo original).
