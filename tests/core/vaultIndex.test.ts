import { beforeEach, describe, expect, test } from "vitest";
import { VaultIndex } from "@core/vaultIndex";

const files: Record<string, string> = {
  "Lore/Crystals/Kyber Crystal Notes.md":
    "---\naliases: [Kyber]\n---\n# Kyber Crystal Notes\n\nFound on [[Ilum]]. #lore\n\n## Attunement\n",
  "Lore/Crystals/Ilum.md": "# Ilum\n\nMethods in [[Kyber Crystal Notes]].\nAlso [[Kyber Crystal Notes#Attunement]].\n#lore/planets\n",
  "Orders/Lightsaber Construction.md":
    "Step 4 needs an attuned [crystal](../Lore/Crystals/Kyber%20Crystal%20Notes.md). #lore\n",
  "Daily/2026-10-02.md": "Attuned the kyber crystal today.\nRead kyber crystal notes again.\n",
};

function build(contents: Record<string, string>): VaultIndex {
  const index = new VaultIndex();
  const toRead = index.setPaths(Object.keys(contents));
  for (const path of toRead) index.update(path, contents[path]);
  return index;
}

describe("VaultIndex", () => {
  let index: VaultIndex;
  beforeEach(() => {
    index = build(files);
  });

  test("finds backlinks from wiki and markdown links", () => {
    const backlinks = index.backlinks("Lore/Crystals/Kyber Crystal Notes.md");
    expect(backlinks.map((b) => b.title)).toEqual(["Ilum", "Lightsaber Construction"]);
    expect(backlinks[0].contexts).toEqual(["Methods in [[Kyber Crystal Notes]].", "Also [[Kyber Crystal Notes#Attunement]]."]);
  });

  test("finds unlinked mentions including aliases", () => {
    const mentions = index.unlinkedMentions("Lore/Crystals/Kyber Crystal Notes.md");
    expect(mentions.map((m) => m.title)).toEqual(["2026-10-02"]);
    expect(mentions[0].context).toBe("Attuned the kyber crystal today.");
  });

  test("counts tags", () => {
    expect(index.allTags()[0]).toEqual({ tag: "lore", count: 2 });
    expect(index.notesTaggedWith("lore").length).toBe(3);
    expect(index.notesTaggedWith("#lore/planets")).toEqual(["Lore/Crystals/Ilum.md"]);
  });

  test("outgoing links resolve", () => {
    const outgoing = index.outgoingLinks("Lore/Crystals/Kyber Crystal Notes.md");
    expect(outgoing.map((o) => o.target)).toEqual(["Ilum"]);
    expect(outgoing[0].resolved).toBe("Lore/Crystals/Ilum.md");
  });

  test("live edits update the index", () => {
    index.update("Daily/2026-10-02.md", "Linked [[Kyber Crystal Notes]] now.\n");
    expect(index.backlinks("Lore/Crystals/Kyber Crystal Notes.md").length).toBe(3);
  });

  test("disk changes reindex", () => {
    const toRead = index.setPaths([...Object.keys(files), "New.md"]);
    expect(toRead).toEqual(["New.md"]);
    index.update("Daily/2026-10-02.md", "See [[Ilum]].\n");
    index.update("New.md", "[[Ilum]]\n");
    expect(index.backlinks("Lore/Crystals/Ilum.md").map((b) => b.title)).toEqual(["2026-10-02", "Kyber Crystal Notes", "New"]);
  });

  test("removed paths drop out of the index", () => {
    index.setPaths(Object.keys(files).filter((path) => path !== "Lore/Crystals/Ilum.md"));
    expect(index.info("Lore/Crystals/Ilum.md")).toBeNull();
    expect(index.backlinks("Lore/Crystals/Kyber Crystal Notes.md").map((b) => b.title)).toEqual(["Lightsaber Construction"]);
    expect(index.outgoingLinks("Lore/Crystals/Kyber Crystal Notes.md")).toEqual([{ target: "Ilum", resolved: null }]);
    expect(index.searchSnapshot().map((n) => n.path)).not.toContain("Lore/Crystals/Ilum.md");
  });

  test("unchanged text is not re-parsed", () => {
    const revision = index.revision;
    expect(index.update("Daily/2026-10-02.md", files["Daily/2026-10-02.md"])).toBe(false);
    expect(index.revision).toBe(revision);
  });

  test("search snapshot has text, tags and properties", () => {
    const note = index.searchSnapshot().find((n) => n.path === "Lore/Crystals/Ilum.md");
    expect(note).toEqual({ path: "Lore/Crystals/Ilum.md", text: files["Lore/Crystals/Ilum.md"], tags: ["lore/planets"], properties: [] });
  });

  test("outgoing links skip attachments and same-note headings", () => {
    const attachments = build({ "Lore/Kyber.md": "![[crystal.png]] [[#Top]] [[Ilum]] [[ilum#Caves]] [[Dagobah]]\n", "Ilum.md": "" });
    expect(attachments.outgoingLinks("Lore/Kyber.md")).toEqual([
      { target: "Ilum", resolved: "Ilum.md" },
      { target: "Dagobah", resolved: null },
    ]);
  });

  test("mentions skip lines that already link and respect the limit", () => {
    const many: Record<string, string> = { "Ilum.md": "# Ilum\n" };
    for (let i = 0; i < 60; i++) many[`Notes/${i}.md`] = "Went to Ilum.\n";
    many["Linked.md"] = "[[Ilum]] — Ilum again\nPlain Ilum mention.\n";
    const big = build(many);
    expect(big.unlinkedMentions("Ilum.md").length).toBe(50);
    expect(big.unlinkedMentions("Ilum.md", 100).find((m) => m.source === "Linked.md")?.context).toBe("Plain Ilum mention.");
  });
});

describe("containsWord", () => {
  test("matches whole words ignoring case and accents", () => {
    expect(VaultIndex.containsWord("kyber", "The Kyber crystal")).toBe(true);
    expect(VaultIndex.containsWord("kyber", "Kyberstone")).toBe(false);
    expect(VaultIndex.containsWord("kyber", "sKyber kyber.")).toBe(true);
    expect(VaultIndex.containsWord("Padme", "Padmé Amidala")).toBe(true);
    expect(VaultIndex.containsWord("Padmé", "padme")).toBe(true);
    expect(VaultIndex.containsWord("ilum", "ilum2")).toBe(false);
    expect(VaultIndex.containsWord("", "anything")).toBe(false);
  });

  test("title is the file name without extension", () => {
    expect(VaultIndex.title("Lore/Crystals/Kyber Crystal Notes.md")).toBe("Kyber Crystal Notes");
    expect(VaultIndex.title("Specs/v1.2 notes.markdown")).toBe("v1.2 notes");
  });
});

describe("VaultIndex.allTasks", () => {
  test("lists open tasks per note, optionally done ones too, filtered by tag", () => {
    const index = build({
      "B.md": "#lore\n- [ ] two\n- [x] done\n",
      "A.md": "- [ ] one\n  - [ ] nested\n",
      "C.md": "- [x] all done\n",
      "D.md": "nothing\n",
    });
    const open = index.allTasks();
    expect(open.map((note) => [note.path, note.tasks.map((task) => task.text), note.open, note.total])).toEqual([
      ["A.md", ["one", "nested"], 2, 2],
      ["B.md", ["two"], 1, 2],
    ]);
    expect(index.allTasks({ includeDone: true }).map((note) => note.path)).toEqual(["A.md", "B.md", "C.md"]);
    expect(index.allTasks({ tag: "#lore" }).map((note) => note.path)).toEqual(["B.md"]);
    expect(index.allTasks({ tag: "nope" })).toEqual([]);
  });
});

describe("VaultIndex.allProperties", () => {
  const index = build({
    "A.md": "---\nstatus: draft\nrating: 4\ntags: [lore, crystals]\ndue: 2026-11-01\nwhen: 2026-11-01T14:30\ndone: true\n---\n",
    "B.md": "---\nStatus: draft\nrating: 9.5\ntags:\n  - lore\n  - lore\ndue: 2026-11-02\nwhen: 2026-11-02 09:00\ndone: false\n---\n",
    "C.md": "---\nstatus: final\nrating: high\nmentors: [Ilia]\nnotes:\n---\n",
    "D.md": "No frontmatter.\n",
  });

  test("counts keys, infers types and gathers values", () => {
    const properties = index.allProperties();
    expect(properties.map((p) => [p.key, p.count, p.type])).toEqual([
      ["rating", 3, "text"],
      ["status", 3, "text"],
      ["done", 2, "checkbox"],
      ["due", 2, "date"],
      ["tags", 2, "list"],
      ["when", 2, "datetime"],
      ["mentors", 1, "list"],
      ["notes", 1, "text"],
    ]);
    const status = properties.find((p) => p.key === "status")!;
    expect(status.values).toEqual([
      { value: "draft", count: 2 },
      { value: "final", count: 1 },
    ]);
    // A note's repeated list item counts once; a single-item inline list is still a list.
    expect(properties.find((p) => p.key === "tags")!.values).toEqual([
      { value: "lore", count: 2 },
      { value: "crystals", count: 1 },
    ]);
    expect(properties.find((p) => p.key === "notes")!.values).toEqual([]);
  });

  test("agreeing numbers type a key as number; the value list is capped", () => {
    const many: Record<string, string> = {};
    for (let i = 0; i < 60; i++) many[`N${i}.md`] = `---\nrating: ${i}\n---\n`;
    const numbers = build(many).allProperties();
    expect(numbers[0].type).toBe("number");
    expect(numbers[0].values).toHaveLength(50);
    expect(build(many).allProperties(5)[0].values).toHaveLength(5);
  });
});

describe("VaultIndex.graph", () => {
  test("has every note, one edge per link, and missing notes as their own nodes", () => {
    const index = build({
      ...files,
      "Ideas.md": "Some day: [[Mustafar]], [[mustafar]] and [[Ideas]].\n",
    });
    const { nodes, edges } = index.graph();
    expect(nodes.filter((n) => !n.missing).map((n) => n.title).sort()).toEqual(["2026-10-02", "Ideas", "Ilum", "Kyber Crystal Notes", "Lightsaber Construction"]);
    expect(nodes.find((n) => n.missing)).toEqual({ id: "missing:mustafar", title: "Mustafar", tags: [], missing: true });
    expect(edges).toContainEqual(["Lore/Crystals/Ilum.md", "Lore/Crystals/Kyber Crystal Notes.md"]);
    expect(edges).toContainEqual(["Lore/Crystals/Kyber Crystal Notes.md", "Lore/Crystals/Ilum.md"]);
    expect(edges).toContainEqual(["Orders/Lightsaber Construction.md", "Lore/Crystals/Kyber Crystal Notes.md"]);
    // Ilum links to Kyber twice (once with a heading) and Ideas links to itself: one edge, no self-link.
    expect(edges.filter(([a, b]) => a === "Lore/Crystals/Ilum.md" && b === "Lore/Crystals/Kyber Crystal Notes.md")).toHaveLength(1);
    expect(edges.filter(([a]) => a === "Ideas.md")).toEqual([["Ideas.md", "missing:mustafar"]]);
  });
});

describe("VaultIndex incremental backlinks and granular revisions", () => {
  test("updates inverted backlinks on edit and keeps metadata revisions stable on plain body edits", () => {
    const index = build({
      "A.md": "---\nstatus: open\ntags: [lore]\n---\n# Heading\nSee [[B]].\n",
      "B.md": "Target note.\n",
    });
    expect(index.backlinkCount("B.md")).toBe(1);
    const propsBefore = index.propertiesRevision;
    const tagsBefore = index.tagsRevision;
    const completionBefore = index.completionRevision;

    // Plain body edit removes link to B without touching properties, tags, aliases or headings.
    index.update("A.md", "---\nstatus: open\ntags: [lore]\n---\n# Heading\nNo links now.\n");
    expect(index.backlinkCount("B.md")).toBe(0);
    expect(index.backlinks("B.md")).toEqual([]);
    expect(index.propertiesRevision).toBe(propsBefore);
    expect(index.tagsRevision).toBe(tagsBefore);
    expect(index.completionRevision).toBe(completionBefore);

    // Changing a frontmatter property bumps propertiesRevision and completionRevision, not tagsRevision.
    index.update("A.md", "---\nstatus: done\ntags: [lore]\n---\n# Heading\nSee [[B]] again.\n");
    expect(index.backlinkCount("B.md")).toBe(1);
    expect(index.propertiesRevision).toBe(propsBefore + 1);
    expect(index.completionRevision).toBe(completionBefore + 1);
    expect(index.tagsRevision).toBe(tagsBefore);
  });
});
