# On the Oblique Strategies

I've had a deck of the cards on my desk for a couple of years now, in the small black box, and I want to write down what they actually do, because the published descriptions — "creativity prompts," "brainstorming aid" — make them sound like something you'd find in a bookstore near the notebooks with inspirational covers. They are not that. Or at least, that isn't the part that matters.

What they do, when they work, is interrupt certainty. Not block. Not lack of ideas. Certainty — the quieter failure mode, where you are fluently doing a thing and the thing is wrong and you can't feel it because the fluency feels like competence.

**"Honor thy error as a hidden intention."**

I pulled this one during a weekend in January when I was trying to get a state-diffing system to emit the right events. The bug: my reducer was firing an update event even when the patch was empty. I had been about to add a guard, a little if-statement to suppress the no-op. Sensible, clean, what any reviewer would want. I drew the card on the way back from the kitchen — I draw one most mornings, not as a ritual exactly, more as a way of marking the transition into work — and I stared at the card for maybe ninety seconds and then didn't add the guard. Instead I started treating the empty-patch event as a first-class signal, meaning "nothing changed but the system checked." It turned out to be exactly what the SSE layer needed for heartbeats. I had been about to throw away a free feature because it looked like a defect. The card didn't tell me that; it made me sit long enough to see it.

The honoring language matters. Eno didn't write *ignore* thy error, or *forgive* it. Honor. Treat it as though someone smarter than you put it there on purpose and your job is to work out why.

**"Use an old idea."**

I find this one the most slippery. The temptation is to read it as "recycle," which is lazy and feels like what it is. The generous reading — the one I think Eno means — is that you probably already solved the problem you're now stuck on, in some other form, five years ago, and you've forgotten, and the act of excavation is the work. Last month I was trying to write the opening of a piece about walking in Lisbon and getting nowhere for three drafts. I drew this card and instead of starting again I opened an old notebook from a trip to Porto in 2019 and copied out, by hand, a paragraph I had written about a tiled wall. I didn't use the paragraph. But I remembered how I had written it — what the attention had been like — and the Lisbon piece started moving within an hour. Not the content. The mode.

**"Do the words need changing?"**

This one I tend to draw at the worst possible moment, which is when I've reached the end of a piece and the ending is fine. Fine is the dangerous register. A fine ending is one that the writer has negotiated down to. I drew it in March at the bottom of an essay I was about to publish, and sat with it, and the answer — after a long uncomfortable hour — was yes, three words in the last sentence needed changing. I changed them. The piece is better. I would not have found those three words by "editing more." The card doesn't ask you to edit. It asks you a flat yes-or-no question and waits, and you have to answer honestly, and most of the time the honest answer is yes, a little.

**"What wouldn't you do?"**

Pulled this one during a long argument — not a fight, a real argument, with a friend, about whether a decision he was making was the right one. I was stuck in the role of reasonable counter-arguer. I excused myself to the kitchen and pulled the card and came back and stopped counter-arguing. I asked him what he wouldn't do, in the situation, under any circumstances. He answered for about ten minutes. I learned more about what he actually wanted from those ten minutes than from the previous hour of back-and-forth, because the shape of a person's refusals is often more legible than the shape of their goals. The conversation didn't resolve. It became a different conversation, which was the point.

---

I should say: most days the card I draw is irrelevant or obtuse, and I put it back and get on with things. Maybe one in five is useful. Maybe one in twenty is the kind of useful I've described here. This is probably the correct ratio. If every card hit, they would stop being oblique, which is the whole trick — that they come at your problem from a direction you didn't invite, most of the time uselessly, and occasionally in a way that saves you from yourself. You can't optimize for that. You can only keep drawing.
