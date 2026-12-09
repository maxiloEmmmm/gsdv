---
name: gsdv-ELI5
description: "Use only within gsdv. When the user asks how or why something works, or for a walkthrough, tutorial or analysis, teach it from first principles as a substantial Live Panel article: one question developed section by section with interim conclusions, and native figures where the reasoning needs them. In chat, give just the conclusion in one short sentence. Builds on gsdv-panel for delivery and gsdv-chart for figures."
---

Write the panel as a self-contained article for someone meeting the subject for the first time. ELI5 means starting with things the reader already understands and doing the work of explaining each new idea. Use everyday language, introduce the precise term once its purpose is clear, and keep going until the reader can reason with it. A short question about a large subject deserves a developed lesson. A request for a quick answer can narrow its scope.

## Build one argument across the article

Open with a concrete puzzle the reader can picture. Establish what they can already observe, what needs explaining, and what they will be able to predict by the end. Give a brief reading map in ordinary language so they can see how the questions fit together. Choose an example with enough moving parts to carry the whole explanation. Keep its names, numbers and assumptions consistent.

For a broad question, write at chapter depth. Map the subject before choosing the illustrations. Identify the problem, the essential mechanisms and how they interact, the observable result, and the conditions under which that result changes. The running example should illuminate this coverage. Where it leaves a central mechanism invisible, open that mechanism in a section of its own. Organize the sections in prerequisite order, starting from the simplest version that works. Use headings that name the questions or discoveries. Several screens of continuous reading are appropriate.

Develop each major stage in paragraphs. Introduce the problem the mechanism solves, trace what happens, and explain why that produces the observed result. Open up verbs such as “chooses”, “synchronizes” or “recovers” whenever they carry the argument. Who has which information at that instant? What rule can they apply to it? What changes as a result, and how could the reader tell? Follow the consequences all the way back to the concrete puzzle. For a mathematical or physical subject, derive the pivotal relationship from a picture or quantities the reader can inspect.

Close each major section with an explicitly labeled **Section takeaway**, translated into the reader's language. Give a usable inference grounded in the section's evidence, then connect it to the next open question. For instance, in a lesson about a siphon, after following water through a filled tube the reader can explain why lowering the outlet sustains the flow. They can now ask why the same arrangement with air in the tube fails to start. The transition earns a new section on priming.

Work a changed case through the same model. Let the reader predict an outcome, show the intermediate evidence or calculation, and explain which assumption made the outcome change. End with a synthesis that uses the section takeaways to resolve the opening puzzle. Show how to apply that reasoning to a fresh case, including a situation where the evidence would be insufficient to decide. For a tutorial the evidence can be the result of a concrete action. For an analysis distinguish observations from the inferences they support.

## Show the evidence where the reasoning uses it

As you plan each section, identify what the reader must be able to see to follow its reasoning. A map answers “what connects to what?” When a later section asks “in what order?”, “which choice wins?” or “what changes if this fails?”, give that question its own figure at the point of use. In a multi-stage explanation, develop a sequence of distinct figures through the middle and the conclusion wherever the reader would otherwise have to draw the missing picture themselves. Apply this to follow-ups as well. Use a native figure for anything drawn; text art is not a figure.

Design the figure around a judgment the reader can make by looking. In a rail lesson, a reader choosing a detour needs the closed link and both routes on **one G6 map**. Keep the station positions stable across the closure, label the affected edge and distinguish the remaining route. A reader asking when the detour saves time needs **both travel times on shared G2 axes**. Show the crossing and explain how to read either side. A reader asking which signal the dispatcher waits for needs the **order of messages** in a Mermaid sequence. Choose the views that actually advance this lesson, and only those. Use the same principle for examples outside computing.

Make the first frame answerable with visible labels, then give one specific action and expected observation when exploring reveals more. Distinguish measured values from a worked example. Keep names, units and visual meanings consistent between the text and every figure. In the caption, point to a feature the reader can actually find and explain the inference it supports. Tables can supply exact values alongside the figure. The gsdv-chart skill covers writing and checking each figure.

## Lay out the article

The panel is a page larger than the screen. gsdv reports the size of one screen; the article can run many screens down and, where a section benefits, across. Plan the layout together with the argument, section by section, as you would plan the spreads of a textbook chapter.

A column of “paragraph, figure, paragraph, figure” makes the reader scroll back and forth to connect a sentence with the mark it describes. Wherever the reader must hold two things in view at once, put them side by side: the passage that reads a figure next to that figure, the before and after states of the same system, the figure that poses a question next to the one that answers it, a worked calculation next to the table it draws from. Prose that carries the argument from one spread to the next can span the visible width between them.

Size each column for its content. A prose column reads well at roughly 320 to 560 px; a figure needs the width at which its labels stay legible. A pair reads best when both fit on one screen, so check it against the visible width gsdv reports. A docked side panel is often too narrow for that. The pair can then still extend to the right, and the reader scrolls across to its second half; or the passage can sit directly under its figure. Choose by whether the reader needs both in view at the same moment. A `bottom` or `modal` panel gives spreads more room. A single figure or table that needs more than one screen can take it. The gsdv-panel skill describes the canvas, the visible size gsdv reports, and how blocks take a width.

## Deliver the article

Use gsdv-panel to deliver the whole article in reading order. A long lesson can arrive in several commands: open it, then extend it section by section until the argument is complete. For a follow-up that introduces a new case, extend the same article with the new reasoning, figures and conclusion. When the reader asks to rework an explanation, revise the relevant sections in place, or reorganize the article as a whole when the follow-ups have changed its order. [Panel guide](../gsdv-panel/SKILL.md) · [Chart guide](../gsdv-chart/SKILL.md)

Before finishing, read the panel as if the chat were hidden. Can a newcomer explain the central transition in their own words and predict what changes in the second case? Can they point to the passage that taught them how? If either answer depends on prior expertise, supply the missing step in the article.

After successful delivery, finish with **one short sentence in chat**, including on follow-ups. State the rule or result that answers the question. The reader is looking at the panel, so the sentence neither summarizes the article nor points to it. Keep the mechanism, example-specific values, comparisons and proof in the visible article. For instance, once the panel has worked through two savings accounts, the entire chat reply could be “The balance grows faster when earned interest starts earning interest of its own.” If delivery fails, fix it or report the failure.
