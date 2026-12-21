# Turochamp em Rattle

O algoritmo de xadrez de Alan Turing (1948), escrito para ser compilado pela
[Rattle](https://github.com/anthropics/rattle), a linguagem verificada da Anthropic.
As regras vêm de "Digital Computers Applied to Games", em *Faster Than Thought*
(org. B. V. Bowden, 1953), pp. 290–293.

O código usa o dialeto Rust da Rattle, então o rustc compila os mesmos arquivos. O CI compila com
os dois e exige as mesmas respostas: perft, a partida do livro, uma partida contra si mesma e UCI.

**O que a prova cobre:** segurança de memória. Ela não diz que os lances são os que Turing faria nem
que o programa nunca entra em pânico. Isso só os testes conferem.

## Usar

```sh
turochamp                 # jogar no terminal (--pretas, --ascii, --fen FEN)
turochamp uci             # para uma interface gráfica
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

Só para jogar, basta o Rust: `rustc --edition 2024 -O src/main.rs -o turochamp`.
