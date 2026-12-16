#import "AudioCapture.h"

// An input can disappear between querying the format and installing the tap.
// AVFAudio raises NSException for this race, which Swift do/catch cannot catch.
bool AstrionStartAudio(AVAudioEngine *engine, AVAudioNodeTapBlock tap) {
    @try {
        AVAudioInputNode *input = engine.inputNode;
        AVAudioFormat *format = [input outputFormatForBus:0];
        if (format.sampleRate <= 0 || !format.channelCount) return false;
        [input installTapOnBus:0 bufferSize:2048 format:format block:tap];
        [engine prepare];
        return [engine startAndReturnError:nil];
    } @catch (NSException *exception) {
        return false;
    }
}

void AstrionStopAudio(AVAudioEngine *engine) {
    @try {
        [engine stop];
        [engine.inputNode removeTapOnBus:0];
    } @catch (NSException *exception) {
        // A disconnected device may already have invalidated the input node.
    }
}
