/** Reads QR codes from the phone's camera, which is on only between start and stop. */

/** Often enough to feel immediate, and the phone stays cool. */
const LOOK_EVERY_MS = 120;
/** The side of the picture that is searched, in pixels. */
const SIDE = 720;

export type ScanProblem = 'refused' | 'no-camera';

/**
 * Shows the camera in `video` and calls `onText` for each code it sees, the same one again and
 * again. Returns what stops it.
 */
export function startScanner(
  video: HTMLVideoElement,
  onText: (text: string) => void,
  onProblem: (problem: ScanProblem) => void,
): () => void {
  let stopped = false;
  let stream: MediaStream | undefined;
  let next: ReturnType<typeof setTimeout> | undefined;

  const stop = () => {
    stopped = true;
    clearTimeout(next);
    for (const track of stream?.getTracks() ?? []) track.stop();
    video.srcObject = null;
  };

  const start = async () => {
    // Only who scans needs it, and it is larger than the rest of the screen.
    const { decodeQR } = await import('qr/decode.js');
    stream = await navigator.mediaDevices.getUserMedia({
      audio: false,
      video: { facingMode: 'environment', width: { ideal: 1280 }, height: { ideal: 720 } },
    });
    // Closed while Android was asking about the camera.
    if (stopped) {
      stop();
      return;
    }
    video.srcObject = stream;
    await video.play();
    const canvas = document.createElement('canvas');
    const picture = canvas.getContext('2d', { willReadFrequently: true });
    const look = () => {
      const side = Math.min(video.videoWidth, video.videoHeight);
      if (picture && side > 0) {
        canvas.width = canvas.height = Math.min(side, SIDE);
        // The middle, which is what the screen shows.
        const left = (video.videoWidth - side) / 2;
        const top = (video.videoHeight - side) / 2;
        picture.drawImage(video, left, top, side, side, 0, 0, canvas.width, canvas.height);
        try {
          onText(decodeQR(picture.getImageData(0, 0, canvas.width, canvas.height)));
        } catch {
          // No code in this picture.
        }
      }
      if (!stopped) next = setTimeout(look, LOOK_EVERY_MS);
    };
    look();
  };

  start().catch((error: unknown) => {
    if (stopped) return;
    stop();
    const refused = error instanceof DOMException && error.name === 'NotAllowedError';
    onProblem(refused ? 'refused' : 'no-camera');
  });
  return stop;
}
