# TOJI Mods

Mods para GTA VI no PC rodando pelo **[Tequila](https://github.com/recompdev/tequila)** em **Native Rendering**, reunidos em uma DLL só, com menu próprio dentro do jogo.

O projeto dá continuidade aos mods do BBC com ideias diferentes, integrações e novas correções.

> *English: a set of GTA VI mods for Tequila's Native Rendering, based on BBC Mods, with its own in-game menu, fixes and OStimGTA support. Works with Native Rendering only; the Classic version is untested and may not work. Source code only, GPL-3.0.*

| | |
|---|---|
| **Versão** | 1.6.2 |
| **Compatível com** | Tequila 0.8.2, **somente em Native Rendering** |
| **Versão Classic** | não testada: não sabemos se funciona |
| **Menu** | tecla **Home** |
| **Idiomas do menu** | português, inglês e chinês (parte dos textos ainda aparece em inglês) |
| **Licença** | GPL-3.0 |

> [!WARNING]
> **O TOJI Mods é compatível apenas com o Native Rendering do Tequila.** Ele foi feito e testado só nesse modo. Não sabemos se funciona na versão Classic, então use nela por sua conta e risco.

> [!IMPORTANT]
> **Conteúdo para maiores de 18 anos.** Projeto de fãs, sem fins lucrativos e sem vínculo com a Rockstar Games ou a Take-Two. É preciso ter o próprio jogo: nenhum arquivo dele é distribuído aqui.

> [!NOTE]
> Este repositório tem **só o código-fonte**. Ainda não há instalador para baixar. Veja [o que não está incluído](#o-que-não-está-incluído).

## Mods inclusos

### Velvet
Continuação do Intimacy, com foco em interações com os NPCs.
- Paquera com quem está no meio da tela (**F8**), com janelas próprias. O NPC fica calmo durante a conversa.
- NPCs por perto podem dançar junto com você, se aproximar e depois voltar ao que faziam.
- Dançando na rua, um cliente pode surgir a pé. A chance é ajustável, de 10% a 75%.
- Turno na boate, com pole dance, clientes e cabine.
- Zoom da câmera pela roda do mouse durante as danças.

### Body Studio e OBody
Ajustes de corpo, rosto, cabelo e maquiagem dos personagens, com presets que podem ser salvos e trocados. O OBody abre a lista de presets em uma janela própria ao olhar para um NPC (tecla **O**, por padrão).

### Lucia Emotes
Poses e danças para usar a qualquer momento.

### Guarda-roupa
- **Porta-malas:** troque de roupa usando o carro.
- **Mandy e Vicki:** uma aba com as roupas delas.
- **Undress:** tira peças de roupa individualmente.

### Classic Mode
Opções como combate livre, karma livre e poder roubar qualquer carro.

### Correções
- Trocar de arma e de rádio pela roda do mouse (TrueKeys).
- Clicar com o mouse nas opções do menu de pausa (TrueKeys).
- A maquiagem da Lucia não sai (Persistent Makeup).
- Cabelo mais estável com DLSS (experimental).

### Menu TOJI
Busca, cor ajustável, abas por mod e suporte a mouse e teclado. A versão instalada aparece no rodapé.

### TOJIHook
Carrega scripts e plugins feitos para ViceHook e VISE. Ele é baseado no BBCVIHook, e o código dele **não está neste repositório**.

## Suporte ao OStimGTA

O **OStimGTA**, de charleskleinman, é um mod separado e **opcional**. Ele não faz parte do TOJI Mods, não vem junto e não é modificado.

**Repositório oficial: https://github.com/charleskleinman/OStimGTA**

O que o TOJI Mods faz quando ele está instalado:
- O Velvet descansa enquanto o OStimGTA está com o menu aberto ou em cena, para os dois não brigarem.
- Depois de uma conversa aceita, o TOJI pode começar com uma pose leve ou um beijo. O resto você escolhe no menu do próprio OStimGTA.
- **Visual TOJI:** a interface dele é desenhada no estilo e nas cores do menu TOJI.
- **Sem lavagem constante (Bugfix):** evita lavar a cada segundo quem já está limpo.
- A correção da maquiagem para durante a cena e volta depois.
- Uma aba no menu TOJI traz os ajustes gerais dele, como teclas, som, câmera e luz.

### Como instalar o OStimGTA para funcionar no TOJI Mods

Instale o TOJI Mods primeiro.

1. Feche o jogo e o Tequila.
2. Baixe a versão mais recente em [Releases do OStimGTA](https://github.com/charleskleinman/OStimGTA/releases) e extraia o arquivo.
3. Abra o `OStimGTA_Installer.exe`.
4. Na pasta de destino, **não use a pasta sugerida**. Escolha a pasta de plugins do TOJIHook, dentro da pasta do Tequila:
   ```
   <pasta do Tequila>\mods\TOJIHook\vice
   ```
5. Deixe marcada a opção **Install / update OStimGTA.asi** e clique em **Install / Update**.
6. Confira se ficou assim:
   ```
   mods\
   ├── TOJI.dll
   ├── TOJIHook.dll
   └── TOJIHook\
       └── vice\
           ├── OStimGTA.asi
           ├── OStimGTA.ini
           └── OStimGTA\
   ```
7. Abra o jogo e aperte **Home**. Se deu certo, a aba **OStimGTA** deixa de ficar cinza e mostra "Detectado".

**Se você já usa o VISE ou o ViceHook instalado à parte**, coloque o OStimGTA na pasta dele, seguindo as instruções do repositório oficial. Não instale nos dois lugares.

### Teclas com o OStimGTA

O TOJI Mods traz um `OStimGTA.ini` com estas teclas. Um arquivo que já existe nunca é trocado; nesse caso, valem as teclas que estiverem nele.

| Tecla | O que faz |
|---|---|
| **F8** | Conversa com o NPC (TOJI) |
| **F7** | Menu do OStimGTA |
| **Backspace** | Encerra a cena |
| **F6** | Câmera livre |
| **F3** | Mostra ou esconde os painéis |
| **-** e **=** | Velocidade |

Mudanças feitas na aba OStimGTA do menu TOJI valem a partir da próxima vez que o jogo abrir. A exceção são as opções do próprio TOJI, que valem na hora.

### Não funcionou?
- **Aba cinza:** o `OStimGTA.asi` não foi carregado. Confira a pasta do passo 4.
- **Menu abre, mas sem animações:** faltou a pasta `OStimGTA\` ao lado do `.asi`. Rode o instalador dele de novo.
- **Outro problema:** veja `logs\toji.log`, na pasta do Tequila. Ele recomeça a cada vez que o jogo abre, então copie antes de abrir de novo.

## Compilar

Requisitos: Windows, Rust (MSVC) e as ferramentas de C++ do Visual Studio.

```powershell
cd mods-src\payload
cargo build --release
```

O resultado fica em `mods-src\payload\target\release\TOJI.dll`.

| Pasta | Conteúdo |
|---|---|
| `mods-src\payload` | A `TOJI.dll`: junta os mods, o menu e as correções |
| `mods-src\src` | Base comum e traduções (`lang_ptbr.tsv`) |
| `mods-src\ui` | Janelas do menu, diálogos e OBody |
| `mods-src\mods` | Código de cada mod |
| `toji-instalador` | Instalador em português, inglês e espanhol |

### O que não está incluído

- O código do BBCVIHook e as DLLs dele, porque o projeto original não declara uma licença.
- As animações do Velvet e outros arquivos cuja origem ou permissão de redistribuição não foi confirmada.
- Executáveis, DLLs prontas e arquivos do jogo.

Por isso, a `TOJI.dll` compila, mas o Velvet fica sem as animações dele. O instalador só compila com `mods-src\tools\pester-ui-patcher\assets\pester_ui_pack.bin`, que também ficou de fora.

## Créditos

| Autor | Contribuição | Licença |
|---|---|---|
| **fxceless**, **[Bd105](https://github.com/Bd105/bbc-mods)** e colaboradores | BBC Mods e Intimacy (VISF), a base do TOJI e do Velvet | GPL-3.0 |
| **fxceless**, **[Bd105](https://github.com/Bd105/BBCVIHook)** e colaboradores | BBCVIHook, a base do TOJIHook | não declarada |
| **toji1x1x1** | TOJI Mods e Velvet: continuidade, integrações e novas correções | GPL-3.0 |
| **[FiveNine](https://github.com/FiveNine/truekeys)**, com pesquisa de **Night6767** | TrueKeys: roda do mouse e mouse no menu de pausa | GPL-3.0-only |
| **[Vausito](https://github.com/Vausito/persistent-makeup)** | Persistent Makeup | MIT |
| **[charleskleinman](https://github.com/charleskleinman/OStimGTA)** | OStimGTA, mod separado com o qual o Velvet convive | GPL-3.0 |
| **[recompdev](https://github.com/recompdev/tequila)** | Tequila | ver o projeto |

O desenvolvimento teve ajuda de ferramentas de IA.

## Licença

O TOJI Mods como um todo segue a **[GPL-3.0](LICENSE)**, sem "ou posterior", por causa das partes do TrueKeys. Quem distribuir uma versão modificada precisa manter a licença e os créditos e oferecer o código-fonte.

O texto da licença MIT do Persistent Makeup está em `mods-src\payload\native\persistent_makeup.LICENSE`. A licença do projeto não dá nenhum direito sobre GTA VI ou qualquer material da Rockstar Games / Take-Two. Se os detentores dos direitos pedirem a remoção, o repositório sai do ar.