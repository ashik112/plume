function setup() {
  createCanvas(400, 400);
  background(255);
  noStroke();
  fill('#2a9d8f');
  for (let i = 0; i < 12; i++) {
    for (let j = 0; j < 12; j++) {
      circle(32 + 30 * i, 32 + 30 * j, 22);
    }
  }
  noLoop();
}
