import { X } from "@phosphor-icons/react/X";
import { useEffect, useState } from "react";
import { type Citation, type RuleCard, useAction } from "@/api";
import { Button, Checkbox, Drawer, errorText, Field, IconButton, Select, Stack, TextArea, TextInput, toast } from "@/kit";
import s from "./rules.module.css";

/** A card that does not exist yet, for words found in a document. */
export function blankCard(namespace: string, cite: Citation): RuleCard {
  return {
    id: "",
    namespace,
    title: "",
    statement: "",
    interpretation: "",
    params: [],
    evidence: [cite],
    counterexamples: [],
    contradicts: [],
    ambiguities: [],
    status: "draft",
    reviews: [],
    version: 0,
    history: [],
    gates_proposals: false,
    tests: [],
    updated_at: 0,
  };
}

const lines = (t: string) =>
  t
    .split("\n")
    .map((l) => l.trim())
    .filter(Boolean);

/** The wording of a rule: a new one from a passage, or a change to one that exists. */
export function EditCard({ card, cards, onClose, onSaved }: { card: RuleCard | null; cards: readonly RuleCard[]; onClose: () => void; onSaved: (card: RuleCard) => void }) {
  const save = useAction("library.save_card");
  const [draft, setDraft] = useState<RuleCard | null>(null);
  const [unclear, setUnclear] = useState("");
  const [counter, setCounter] = useState("");
  const [missing, setMissing] = useState(false);
  useEffect(() => {
    setDraft(card);
    setUnclear(card?.ambiguities.join("\n") ?? "");
    setCounter(card?.counterexamples.join("\n") ?? "");
    setMissing(false);
    save.clear();
    // A fresh form for each card that is opened.
  }, [card]);
  if (!card || !draft) return null;
  const fresh = card.version === 0;
  const approved = card.status === "approved";
  const set = (patch: Partial<RuleCard>) => setDraft({ ...draft, ...patch });
  const submit = async () => {
    if (!draft.title.trim() || !draft.statement.trim()) return setMissing(true);
    const done = await save.run({
      ...draft,
      title: draft.title.trim(),
      statement: draft.statement.trim(),
      interpretation: draft.interpretation.trim(),
      ambiguities: lines(unclear),
      counterexamples: lines(counter),
    });
    if (!done) return;
    toast(
      fresh
        ? "The rule is saved as a draft."
        : done.version === card.version
          ? "Nothing was changed."
          : approved
            ? `Saved as version ${done.version}. The rule is back in review.`
            : `Saved as version ${done.version}.`,
      "done",
    );
    onSaved(done);
  };
  const others = cards.filter((c) => c.id !== card.id && !draft.contradicts.includes(c.id));
  return (
    <Drawer
      open
      onClose={onClose}
      width={560}
      title={fresh ? "Create a rule" : `Edit “${card.title}”`}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" busy={save.busy} onClick={submit}>
            {fresh ? "Save as draft" : approved ? "Save and send to review" : `Save as version ${card.version + 1}`}
          </Button>
        </>
      }
    >
      <Stack gap={4}>
        {approved && (
          <p className={s.notice} role="note">
            This rule is approved. Any change to it sends it back to review{card.gates_proposals ? ", and paper proposals stop until it is approved again" : ""}.
          </p>
        )}
        <Field label="Title" error={missing && !draft.title.trim() ? "Give the rule a short name." : null}>
          <TextInput data-autofocus value={draft.title} onChange={(title) => set({ title })} />
        </Field>
        <Field label="Statement" hint="The rule in one or two plain sentences." error={missing && !draft.statement.trim() ? "Say what the rule is." : null}>
          <TextArea rows={3} value={draft.statement} onChange={(statement) => set({ statement })} />
        </Field>
        <Field label="How it is read" optional hint="What you take it to mean in practice.">
          <TextArea rows={3} value={draft.interpretation} onChange={(interpretation) => set({ interpretation })} />
        </Field>
        {draft.evidence.length > 0 && (
          <section aria-label="Quotes">
            <h3 className={s.subhead}>Quotes</h3>
            <ul className={s.cites}>
              {draft.evidence.map((c, i) => (
                <li key={i} className={s.citeEdit}>
                  <div>
                    <blockquote>{c.quote}</blockquote>
                    <p className={s.citeFrom}>
                      <span className="num">{c.locator}</span>
                    </p>
                  </div>
                  <IconButton
                    size="sm"
                    label={`Remove the quote from ${c.locator}`}
                    icon={<X weight="light" size={14} />}
                    onClick={() => set({ evidence: draft.evidence.filter((_, n) => n !== i) })}
                  />
                </li>
              ))}
            </ul>
          </section>
        )}
        {draft.params.length > 0 && (
          <section aria-label="Where the numbers come from" className={s.origins}>
            <h3 className={s.subhead}>Where the numbers come from</h3>
            {draft.params.map((p) => (
              <Checkbox
                key={p.key}
                label={`A source states “${p.label}”`}
                checked={!p.hypothesis}
                onChange={(on) => set({ params: draft.params.map((q) => (q.key === p.key ? { ...q, hypothesis: !on } : q)) })}
              />
            ))}
          </section>
        )}
        <Field label="What is unclear" optional hint="One point per line.">
          <TextArea rows={3} value={unclear} onChange={setUnclear} />
        </Field>
        <Field label="What does not count" optional hint="One example per line.">
          <TextArea rows={3} value={counter} onChange={setCounter} />
        </Field>
        <div className={s.origins}>
          <Field label="Contradicts" optional hint={draft.contradicts.length === 0 ? "Rules that cannot both be right. Both cards will show it." : undefined}>
            <Select
              value={null}
              placeholder={others.length ? "Choose a rule" : "No other rule"}
              disabled={others.length === 0}
              options={others.map((c) => ({ value: c.id, label: c.title }))}
              onChange={(id) => set({ contradicts: [...draft.contradicts, id] })}
            />
          </Field>
          {draft.contradicts.map((id) => (
            <span key={id} className={s.citeEdit}>
              {cards.find((c) => c.id === id)?.title ?? id}
              <IconButton
                size="sm"
                label={`Remove the contradiction with ${cards.find((c) => c.id === id)?.title ?? id}`}
                icon={<X weight="light" size={14} />}
                onClick={() => set({ contradicts: draft.contradicts.filter((x) => x !== id) })}
              />
            </span>
          ))}
        </div>
        {save.error && (
          <p className={s.failed} role="alert">
            The rule was not saved. {errorText(save.error)}
          </p>
        )}
      </Stack>
    </Drawer>
  );
}
