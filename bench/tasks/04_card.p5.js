function setup() {
  createCanvas(400, 400);
  background('#eef1f5');
  noStroke();
  rectMode(CENTER);

  push();
  drawingContext.shadowOffsetY = 8;
  drawingContext.shadowBlur = 16;
  drawingContext.shadowColor = 'rgba(0, 0, 0, 0.25)';
  fill(255);
  rect(200, 200, 300, 200, 18);
  pop();

  fill('#7c9eb2');
  circle(110, 160, 72);

  rectMode(CORNER);
  fill('#3a4750');
  rect(165, 139, 170, 18, 9);
  fill('#9aa5ad');
  rect(165, 171, 120, 14, 7);

  rectMode(CENTER);
  fill('#3a86ff');
  rect(200, 255, 240, 44, 22);
  noLoop();
}
