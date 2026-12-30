"""Shared result handling for the EPUB/FB2 checks.

A custom action is run detached: Media Desk does not wait for it and never
sees its output or exit code. So a check run with ``--gui`` shows its report
in its own dialog, and a check run without it prints to the console and
returns 0 when there are no errors, 1 when there are, and 2 for a missing
file or bad arguments. Nothing here writes to the book.
"""

from __future__ import annotations

import argparse
import sys
from dataclasses import dataclass, field
from pathlib import Path


@dataclass(frozen=True)
class Issue:
    """One thing found wrong (``error``) or questionable (``warning``)."""

    severity: str
    message: str

    def line(self) -> str:
        return f"{self.severity.upper()}: {self.message}"


@dataclass
class Report:
    """Everything one check found, in the order it was found."""

    issues: list[Issue] = field(default_factory=list)

    def error(self, message: str) -> None:
        self.issues.append(Issue("error", message))

    def warning(self, message: str) -> None:
        self.issues.append(Issue("warning", message))

    @property
    def errors(self) -> int:
        return sum(issue.severity == "error" for issue in self.issues)

    @property
    def warnings(self) -> int:
        return sum(issue.severity == "warning" for issue in self.issues)


def headline(path: Path, report: Report) -> str:
    name = path.name
    if report.errors:
        return f"{name}: {report.errors} error(s), {report.warnings} warning(s)"
    if report.warnings:
        return f"{name}: OK, with {report.warnings} warning(s)"
    return f"{name}: OK"


def show_dialog(title: str, text: str) -> None:
    """Shows the report in a window of its own; blocks until it is closed."""
    import tkinter as tk
    from tkinter import ttk

    root = tk.Tk()
    root.title(title)
    root.geometry("640x420")
    root.withdraw()
    frame = ttk.Frame(root, padding=12)
    frame.pack(fill="both", expand=True)
    box = tk.Text(frame, wrap="word", font="TkDefaultFont")
    scroll = ttk.Scrollbar(frame, orient="vertical", command=box.yview)
    box.configure(yscrollcommand=scroll.set)
    box.pack(side="left", fill="both", expand=True)
    scroll.pack(side="right", fill="y")
    box.insert("1.0", text)
    box.configure(state="disabled")
    ttk.Button(frame, text="Close", command=root.destroy).pack(side="bottom", pady=(8, 0))
    root.deiconify()
    root.lift()
    root.focus_force()
    root.mainloop()


def main(argv: list[str], check, kind: str) -> int:
    """Runs one check over the file named on the command line."""
    parser = argparse.ArgumentParser(description=f"Check a {kind} file without changing it.")
    parser.add_argument("path", help=f"the {kind.lower()} file to check")
    parser.add_argument(
        "--gui",
        action="store_true",
        help="show the report in a dialog instead of printing it (for a custom action)",
    )
    args = parser.parse_args(argv)

    path = Path(args.path)
    report = Report()
    if not path.is_file():
        report.error(f"no such file: {path}")
    else:
        try:
            check(path, report)
        except Exception as exc:  # A broken book must report, not crash silently.
            report.error(f"could not be checked: {exc}")

    text = "\n".join([headline(path, report)] + [issue.line() for issue in report.issues])
    if args.gui:
        try:
            show_dialog(headline(path, report), text)
        except Exception as exc:  # No display: a console that is not there either.
            if sys.stdout is not None:
                print(f"could not show the dialog: {exc}", file=sys.stderr)
                print(text)
    elif sys.stdout is not None:
        print(text)
    return 1 if report.errors else 0
