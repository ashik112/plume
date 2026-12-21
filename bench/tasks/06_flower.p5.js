function setup() {
  createCanvas(400, 400);
  background('#e8f6ef');
  noStroke();
  translate(200, 200);
  fill('#ff6f91');
  for (let i = 0; i < 8; i++) {
    push();
    rotate((i * TWO_PI) / 8);
    ellipse(0, -85, 68, 160);
    pop();
  }
  fill('#ffc75f');
  circle(0, 0, 90);
  noLoop();
}
