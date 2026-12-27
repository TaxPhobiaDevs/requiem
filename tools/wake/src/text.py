"""Generate labeled speech for the configured detector."""
import os
import random


def variants(key):
    items = [s.strip() for s in os.getenv(key, "").split("|") if s.strip()]
    if not items:
        raise ValueError(f"Set {key} before generating speech")
    return items


def phrase():
    return random.choice(variants("WAKE_IPA"))


# Talk said around the phrase (English text, phonemized by the engine).
BEFORE = [
    "oh my god", "no way", "that was insane", "yo", "dude", "bro", "let's go", "wait wait wait", "did you see that",
    "okay", "holy", "nice", "what", "yes", "oh", "that was so clean", "guys", "bro what", "no shot", "are you kidding me",
    "that was crazy", "one tap", "ace", "easy", "insane", "that was sick", "hold on", "okay okay", "oh wow",
    "I can't believe that", "clutch", "he's dead", "first try", "gg", "let's goo", "what a shot", "that's huge",
    "unbelievable", "and that's the game", "triple kill", "look at that", "okay that was good", "yeah", "wow",
]
AFTER = [
    "that was sick", "right now", "please", "lol", "oh my god", "that was insane", "bro", "for real", "quick",
    "now", "yes", "haha", "I need that one", "send it", "nice", "that was clean", "for the montage", "okay",
]

def with_context(core, ctx_before=0.35, ctx_after=0.25):
    """core: ('ipa', s). Returns a list of segments; the phrase is marked."""
    segs = []
    if random.random() < ctx_before:
        segs.append(("text", random.choice(BEFORE) + random.choice([",", "!", ".", ""])))
    segs.append(core)
    if random.random() < 0.2:  # said twice
        segs.append(("ipa", ","))
        segs.append(("phrase", phrase()))
    if random.random() < ctx_after:
        segs.append(("text", random.choice([", ", "! ", ". "]) + random.choice(AFTER)))
    return segs

def positive():
    end = random.choice(["", "", ".", "!", "!", "?", ","])
    return with_context(("phrase", phrase() + end))

# --- near misses: none of these may save a clip ---
NEAR_TEXT = [
    "behind you", "heal me", "I'm going in", "watch out", "get him", "he's one shot", "rotate", "push B", "I'm lagging",
    "what was that", "hey guys", "that's crazy", "wait what", "come here", "let's go", "oh my god", "no way",
]

def negative():
    choices = variants("WAKE_NEAR") if random.random() < 0.6 else NEAR_TEXT
    core = ("text", random.choice(choices) + random.choice(["", ".", "!", "?"]))
    segs = []
    if random.random() < 0.3:
        segs.append(("text", random.choice(BEFORE) + random.choice([",", "!", "."])))
    segs.append(core)
    if random.random() < 0.2:
        segs.append(("text", random.choice([", ", "! ", ". "]) + random.choice(AFTER)))
    return segs
