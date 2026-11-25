export function update(state) {
  if (state.ready)
    if (state.paused)
      state.resume();
    else
      state.run();
  while (state.next());
}
