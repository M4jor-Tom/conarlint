export function update(state) {
  if (state.ready) {
    state.run();
  } else if (state.paused) {
    state.resume();
  }
  while (state.next()) {}
}
