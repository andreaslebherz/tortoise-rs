# 2026-12-09 Bot architecture review: robotics ideas meet an MMO tick

The user (robotics background, BehaviorTree.CPP and Groot) proposed four pillars: active/passive bot tiers,
Tokio actors per map, behaviour trees with a blackboard, and an async LLM sidecar. Review page:
https://claude.ai/artifact/B84f3Jq3JHK2z4PuBhHmPU. Record: `docs/bot-architecture.md`.

What carried over from robotics: fidelity switching (tiers), shared immutable trees with per-agent state,
a perception pass before decisions, reaction delays, a sidecar for slow cognition.

What the MMO changed:
- A bot is a character before it is an entity: who, guild, mail and the AH must see every bot in any tier.
- The win of tiers is fewer awake cells (about 60% of the C++ tick at 1,000 bots), not cheaper AI.
- Actors per map parallelise across maps, but one player keeps nearly all work on one continent: the C++
  server's 1.74 of 12 busy threads. Determinism for replay also rules out scheduler-ordered messages.
- Combat is a scored trade-off (stance dance, procs, mana), so a utility node sits inside the trees.
- Groot2's free monitor stops at 20 nodes; the editor stays, a viewer can come later.

Scale target changed from 5,000 to "as many as the box allows for a lively world".
