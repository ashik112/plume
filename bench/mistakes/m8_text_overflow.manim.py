from manim import *

config.background_color = WHITE
config.frame_width = 8
config.frame_height = 8


def px(x, y):
    return np.array([(x - 200) / 50, (200 - y) / 50, 0])


class Task(Scene):
    def construct(self):
        title = Text("A headline far too long", font="Arial", font_size=84, color=ManimColor('#1d3557')).move_to(px(200, 200))
        self.add(title)
