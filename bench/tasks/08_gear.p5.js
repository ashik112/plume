function setup() {
  createCanvas(400, 400);
  background(255);
  noStroke();
  fill('#4a5568');
  translate(200, 200);
  circle(0, 0, 220);
  for (let i = 0; i < 12; i++) {
    push();
    rotate((i * TWO_PI) / 12);
    rect(-22, -155, 44, 60);
    pop();
  }
  erase();
  circle(0, 0, 90);
  noErase();
  noLoop();
}
