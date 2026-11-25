def badges(scores, show):
    return [7 if n else 3 for n in scores] if show else []
