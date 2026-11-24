# Codelab

`ichnos-priority-inversion.md` is a step-by-step tutorial in the format of [QNX Codelabs](https://qnx.github.io/codelabs/): Google codelab (claat) Markdown with the same metadata header as the sources in [github.com/qnx/codelabs](https://github.com/qnx/codelabs). You record a priority inversion on QNX 8.0 with `tracelogger`, find it with `traceprinter` and `ichnos`, fix it, repeat that for an inversion through message passing, and gate CI.

It has 12 steps and takes about 87 minutes, or about 67 without the optional steps 8 and 9. Steps 1 and 5 to 12 need no QNX installation, because they use the traces committed in `fixtures/`; that path takes about 52 minutes, or about 32 without steps 8 and 9.

To preview it, build `claat` from QNX's fork at [github.com/qnx/tools](https://github.com/qnx/tools) (`cd tools/claat && go install`), then from this folder run `claat export ichnos-priority-inversion.md` (it writes an `ichnos-priority-inversion/` folder) and `claat serve` to open it in a browser.
