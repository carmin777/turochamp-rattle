# Turochamp em Rattle

O algoritmo de xadrez de Alan Turing, escrito para ser compilado pela
[Rattle](https://github.com/anthropics/rattle), a linguagem verificada da Anthropic.
As regras vêm de "Digital Computers Applied to Games", em *Faster Than Thought*
(org. B. V. Bowden, 1953), pp. 290–293.

O código usa o dialeto Rust da Rattle, então o rustc compila os mesmos arquivos. O CI compila com
os dois e exige as mesmas respostas: perft, a partida do livro, partidas de cada motor contra si mesmo e UCI.

**O que a prova cobre:** segurança de memória. Ela não diz que os lances são os que Turing faria nem
que o programa nunca entra em pânico. Isso só os testes conferem.

## Três motores

| `--motor` | O que é |
|---|---|
| `fiel` (padrão) | Uma reconstrução das regras do livro: dois lances completos, depois só os "consideráveis", e o valor posicional só para desempatar. |
| `busca` | As mesmas regras, com mais lances completos à frente enquanto houver tempo. |
| `melhorada` | Inspirada em Turing, não é leitura do texto. Busca moderna, com os termos posicionais (a)–(g) dele no fim das linhas, para os dois lados. |

O texto do livro tem lacunas, e outras leituras são possíveis. Nesta, rocar vale os três pontos da
regra (e), a defesa de T, B e C exige uma retomada legal, e a de peões só a cobertura da casa.
Ela repete 20 dos 29 lances de Turing na partida publicada. Entre mates forçados, joga o mais rápido:
é uma convenção nossa, porque o livro só diz que o mate vale 1000.

## Shannon (1950)

O mesmo programa também joga pelas regras de Claude Shannon, em
["Programming a Computer for Playing Chess"](https://vision.unipv.it/IA1/ProgrammingaComputerforPlayingChess.pdf)
(*Philosophical Magazine*, ser. 7, vol. 41, n. 314). Shannon não publicou um programa pronto, só a
fórmula e duas estratégias:

| `--motor` | O que é |
|---|---|
| `shannon-a` | Tipo A: todos os lances, dois de cada lado, e para ali, mesmo no meio de uma troca. |
| `shannon` | Tipo B: o mesmo, e dali segue capturas, promoções e xeques até a posição ficar estável, no máximo dez lances de cada lado. |
| `shannon-melhorada` | Inspirada em Shannon, não é leitura do artigo: a busca moderna da `melhorada`, com a fórmula dele no fim das linhas, menos um peso: o peão fraco custa 0,2, não 0,5, porque com busca funda o 0,5 pesava demais. |

**Do artigo:** dama 9, torre 5, bispo e cavalo 3, peão 1, rei 200; −0,5 por peão dobrado, atrasado ou
isolado; +0,1 por lance legal; o teste de estabilidade g(P); o sorteio entre lances quase iguais; e
ignorar a repetição de posições.

**Escolhas nossas, onde ele não dá números ou definições:** o que é peão atrasado; "quase igual" é até
0,1; quais lances o tipo B examina depois dos dois primeiros, porque h(P, M) não tem números; qualquer
xeque conta como posição instável; depois dos dois lances, quem joga pode recusar as linhas examinadas;
afogamento vale 0; entre mates, o mais rápido; e um limite de posições por lance, que entra em ação nas
posições complicadas. O livro de aberturas e os termos do apêndice, que
ele cita sem valores, ficaram de fora. As decisões estão comentadas em `src/shannon.rs`.

**O gabarito dele:** em "A Chess-Playing Machine" (*Scientific American*, fevereiro de 1950), Shannon
mostra uma posição em que a máquina sacrificaria torre e dama. O tipo B joga o lance dele, Te8+; o tipo A não.
O CI confere: `3r2kr/ppp2n1p/7B/5q1N/1bp5/2Pp4/PP2RPPP/R2Q2K1 w - - 0 1`.

Por causa do sorteio, a mesma posição pode ter respostas diferentes. `sozinha` joga sem sorteio.

## Usar

```sh
turochamp                 # jogar no terminal (--pretas, --ascii, --fen FEN)
turochamp uci             # para uma interface gráfica
turochamp uci --motor melhorada
turochamp --motor shannon # jogar contra Shannon
turochamp lance FEN       # o lance escolhido e os empates
turochamp partida-1951    # comparar com a partida do livro
turochamp valores         # comparar com os valores anotados por Turing
turochamp perft 5
```

## Compilar

Pede x86-64 com AVX2, Bazelisk e 16 GB de memória. **Com menos, a máquina pode travar**: use o CI.

```sh
scripts/setup.sh
scripts/build.sh turochamp
```

No Android, `scripts/android.sh` gera uma engine por arquivo para o DroidFish (o Actions guarda em `droidfish-arm64`);
essas usam o rustc comum e não passam pela prova da Rattle. Copie para a pasta `DroidFish/uci` do celular.

Um executável com nome terminado em `-busca`, `-melhorada`, `shannon`, `shannon-a` ou `shannon-melhorada` já abre nesse motor.

Só para jogar, basta o Rust: `rustc --edition 2024 -O src/main.rs -o turochamp`.
