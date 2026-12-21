function setup() {
  createCanvas(400, 400);
  background(255);
  noStroke();
  fill('#264653');
  for (let i = 0; i < 8; i++) {
    for (let j = 0; j < 8; j++) {
      if ((i + j) % 2 === 0) {
        rect(50 * i, 50 * j, 50, 50);
      }
    }
  }
  noLoop();
}
