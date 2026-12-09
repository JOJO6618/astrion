interface AvatarPoke {
  conversation_id: string;
  context_reset_at: number;
  streak_id: string;
  count: number;
}

const STREAK_GAP_MS = 2_000;
const STREAK_LIMIT = 100;

export function createAvatarPokes(send: (poke: AvatarPoke) => Promise<unknown>) {
  let streak: AvatarPoke | undefined;
  let lastPokeAt = 0;
  let delivery = Promise.resolve();

  return (conversationId: string, contextResetAt: number, now = performance.now()) => {
    if (!streak || streak.conversation_id !== conversationId || streak.context_reset_at !== contextResetAt
      || now - lastPokeAt > STREAK_GAP_MS) {
      streak = { conversation_id: conversationId, context_reset_at: contextResetAt, streak_id: crypto.randomUUID(), count: 0 };
    }
    lastPokeAt = now;
    if (streak.count >= STREAK_LIMIT) return;
    const count = ++streak.count;
    if (count !== 5 && count % 10 !== 0) return;

    // Copy the milestone before another click changes the streak, and deliver in order.
    const poke = { ...streak };
    delivery = delivery.then(async () => {
      await send(poke);
    }).catch(error => {
      console.warn('[asta] Could not deliver avatar poke', error);
    });
    return delivery;
  };
}
