# SizeSight

**Veja o que ocupa seu disco e libere espaço em segundos.**

![SizeSight no tema escuro](docs/screenshot-dark.png)

SizeSight é um visualizador de espaço em disco open source, portátil e muito rápido para Windows. Ele mostra todo o conteúdo de um disco ou pasta como um **treemap interativo**: cada retângulo é um arquivo ou pasta, com área proporcional ao tamanho. A ideia é ajudar a **inspecionar** e **limpar** o disco.

- **Rápido**: varredura paralela das pastas e, como administrador, leitura direta da MFT do NTFS para analisar discos inteiros em segundos.
- **Ao vivo**: o mapa cresce enquanto o escaneamento acontece.
- **Moderno**: tema claro/escuro que acompanha o Windows, fontes e ícones nativos (Segoe UI / Segoe Fluent Icons), zoom animado.
- **Focado em limpeza**: sugestões automáticas (temporários, caches de navegador, `node_modules`, dumps, instaladores antigos…), cesta de limpeza e envio para a Lixeira.
- **Portátil**: um único `SizeSight.exe` (~8 MB), sem instalador e sem dependências.

## Uso

1. Baixe o `.zip` em *Releases*, extraia e execute `SizeSight.exe`.
2. Escolha um disco, clique em **Escolher pasta…** ou arraste uma pasta para a janela.
3. Navegue pelo mapa:

| Ação | Como |
| --- | --- |
| Entrar numa pasta | Duplo clique ou roda do mouse para cima |
| Voltar / subir | `Backspace`, `Alt+←`, roda para baixo ou botão do meio |
| Avançar | `Alt+→` |
| Detalhes | Passe o mouse sobre um item |
| Ações (abrir, Explorer, cesta, excluir) | Botão direito |
| Excluir item selecionado | `Delete` (Lixeira) / `Shift+Delete` (permanente) |
| Filtrar por nome | `Ctrl+F` |
| Escanear novamente | `F5` |
| Parar escaneamento / limpar seleção | `Esc` |

O painel lateral traz quatro abas:

- **Maiores**: os maiores arquivos e pastas da vista atual.
- **Tipos**: espaço por categoria e extensão. Clique para destacar no mapa.
- **Limpeza**: candidatos à limpeza agrupados, com o total recuperável.
- **Cesta**: os itens marcados, com o total a liberar. Exclua tudo de uma vez.

![Tema claro com sugestões de limpeza](docs/screenshot-light.png)

Por padrão os itens vão para a **Lixeira**. A exclusão permanente pede uma confirmação extra.

### Modo rápido (MFT)

Quando executado como administrador num volume NTFS, o SizeSight lê a *Master File Table* diretamente do disco em vez de percorrer as pastas, o que é muito mais rápido. Sem permissão de administrador, ele usa a varredura paralela automaticamente. O botão **Reiniciar como administrador** faz a troca.

### Configurações portáteis

As preferências (tema, modo de cor, painel lateral) ficam em `sizesight.ini`, ao lado do executável. Se essa pasta não permitir escrita, o arquivo vai para `%APPDATA%\SizeSight\`.

## Compilando

Requer Rust estável (1.95+) com o toolchain MSVC.

```sh
cargo build --release -p sizesight-app
# → target/release/SizeSight.exe
```

Testes e benchmark do motor de escaneamento:

```sh
cargo test --workspace
cargo run --release -p sizesight-core --example bench -- C:\
```

## Arquitetura

```
crates/
  sizesight-core/   motor sem UI: árvore compacta, scanners, layout do treemap, análises
    tree.rs         arena de nós (u32), nomes num único buffer: milhões de arquivos sem 1 alocação/nó
    scan/walk.rs    varredura paralela (FindFirstFileExW + LARGE_FETCH), sem seguir junções
    scan/mft.rs     leitor da MFT do NTFS (boot sector → data runs → registros FILE)
    layout.rs       treemap squarified aninhado com LOD (itens minúsculos viram um bloco)
    analysis.rs     maiores itens, uso por tipo e detectores de limpeza
  sizesight-app/    binário egui + wgpu (DirectX 12)
    app.rs          estado, ações, jobs em segundo plano
    ui/             treemap, barra de ferramentas, painel lateral, tela inicial
    platform/       Win32: unidades, elevação, Lixeira, Explorer, seletor de pasta
```

O treemap é desenhado como uma única malha de GPU por frame. O layout é recalculado só quando a vista, o tamanho da janela ou os dados mudam, e durante o escaneamento no máximo ~7 vezes por segundo.

O ícone do app é gerado por `python tools/make_icon.py`.

## Licença

Licenciado sob [MIT](LICENSE-MIT) ou [Apache-2.0](LICENSE-APACHE), à sua escolha.
