import { describe, expect, it } from "vitest";
import {
  clearFormatting,
  insertBlock,
  insertCallout,
  insertCodeBlock,
  insertLinkWithUrl,
  insertWikilink,
} from "../../src/editor/commands.js";
import { tableCommands, tableContextAt } from "../../src/editor/tableEditing.js";
import { makeView } from "./helpers";

describe("formatting toolbar commands", () => {
  it("clearFormatting strips inline markdown and links in a selection", () => {
    const doc = "Hello **bold** and *italic* and `code` and [site](https://example.com) and [[Note|Alias]]";
    const view = makeView(doc, doc.length, [], 0);
    expect(clearFormatting(view)).toBe(true);
    expect(view.state.doc.toString()).toBe("Hello bold and italic and code and site and Alias");
  });

  it("clearFormatting unwraps markers immediately surrounding the selection", () => {
    const view = makeView("Say **hello** now", 11, [], 6);
    expect(clearFormatting(view)).toBe(true);
    expect(view.state.doc.toString()).toBe("Say hello now");
  });

  it("clearFormatting strips line prefix when cursor is collapsed", () => {
    const view = makeView("### Section Title", 8);
    expect(clearFormatting(view)).toBe(true);
    expect(view.state.doc.toString()).toBe("Section Title");
  });

  it("insertCodeBlock inserts a typed fenced block and places cursor in body", () => {
    const view = makeView("", 0);
    expect(insertCodeBlock(view, "ts")).toBe(true);
    expect(view.state.doc.toString()).toBe("```ts\n\n```");
    expect(view.state.selection.main.head).toBe(6);
  });

  it("insertCallout supports custom type and collapsible flag", () => {
    const view = makeView("", 0);
    expect(insertCallout(view, "warning", true)).toBe(true);
    expect(view.state.doc.toString()).toBe("> [!warning]-\n> ");
  });

  it("insertLinkWithUrl and insertWikilink format links cleanly", () => {
    const webView = makeView("Holocron", 8, [], 0);
    expect(insertLinkWithUrl(webView, "https://example.com")).toBe(true);
    expect(webView.state.doc.toString()).toBe("[Holocron](https://example.com)");

    const wikiView = makeView("Ideas", 5, [], 0);
    expect(insertWikilink(wikiView)).toBe(true);
    expect(wikiView.state.doc.toString()).toBe("[[Ideas]]");
  });

  it("insertBlock handles math, footnotes, and note covers", () => {
    const mathView = makeView("", 0);
    expect(insertBlock(mathView, "math")).toBe(true);
    expect(mathView.state.doc.toString()).toBe("$$\n\n$$");

    const fnView = makeView("Claim", 5);
    expect(insertBlock(fnView, "footnote")).toBe(true);
    expect(fnView.state.doc.toString()).toBe("Claim[^1]\n\n[^1]: ");

    const coverView = makeView("# Title", 0);
    expect(insertBlock(coverView, "cover")).toBe(true);
    expect(coverView.state.doc.toString()).toContain("icon: 📝\nbanner: ");
  });

  it("tableAlign commands toggle column alignment and tableContextAt reports it", () => {
    const table = "| A | B |\n| --- | --- |\n| 1 | 2 |";
    const view = makeView(table, 2); // inside header cell A
    expect(tableContextAt(view.state, view.state.selection.main.head)).toEqual({ align: null });
    expect(tableCommands.tableAlignCenter(view)).toBe(true);
    expect(tableContextAt(view.state, view.state.selection.main.head)).toEqual({ align: "center" });
    expect(view.state.doc.toString()).toContain(":-:");
    // Calling again clears alignment back to null
    expect(tableCommands.tableAlignCenter(view)).toBe(true);
    expect(tableContextAt(view.state, view.state.selection.main.head)).toEqual({ align: null });
  });
});
