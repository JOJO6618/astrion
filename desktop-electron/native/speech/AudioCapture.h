#import <AVFoundation/AVFoundation.h>

NS_ASSUME_NONNULL_BEGIN
bool AstrionStartAudio(AVAudioEngine *engine, AVAudioNodeTapBlock tap);
void AstrionStopAudio(AVAudioEngine *engine);
NS_ASSUME_NONNULL_END
