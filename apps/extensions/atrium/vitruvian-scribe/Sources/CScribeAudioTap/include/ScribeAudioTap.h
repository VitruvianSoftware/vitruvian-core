// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

// Core Audio process taps for Vitruvian Scribe meetings, created through
// Objective-C so `bin/tool` links no tap symbol that early macOS 14 lacks.
//
// The SDK marks CATapDescription's initialisers as available from macOS 14.0,
// but early Sonoma does not have them, so the class is looked up by name and
// messaged only on the 14.4 path the Swift side checks for. Written for
// Scribe (MIT); the approach follows Apple's documented tap API.

#ifndef VITRUVIAN_SCRIBE_AUDIO_TAP_H
#define VITRUVIAN_SCRIBE_AUDIO_TAP_H

#import <Foundation/Foundation.h>
#import <CoreAudio/AudioHardware.h>
#import <CoreAudio/AudioHardwareTapping.h>
#import <CoreAudio/CATapDescription.h>

NS_ASSUME_NONNULL_BEGIN

/// A private, unmuted, mono tap of every process except `excludedProcesses`
/// (Core Audio process objects, not PIDs). Answers the tap's UUID string and
/// writes its object id to `outTapID`, or answers nil when Core Audio refuses.
static inline NSString * _Nullable ScribeCreateMonoGlobalTap(NSArray<NSNumber *> *excludedProcesses,
                                                            NSString *name,
                                                            AudioObjectID *outTapID)
    NS_SWIFT_NAME(scribeCreateMonoGlobalTap(excluding:name:tapID:))
    API_AVAILABLE(macos(14.4)) {
    Class tapClass = NSClassFromString(@"CATapDescription");
    if (tapClass == nil) return nil;
    CATapDescription *description = [[tapClass alloc] initMonoGlobalTapButExcludeProcesses:excludedProcesses];
    if (description == nil) return nil;
    description.name = name;
    description.privateTap = YES;
    description.muteBehavior = CATapUnmuted;
    NSUUID *uuid = description.UUID;
    if (uuid == nil) return nil;
    AudioObjectID tap = kAudioObjectUnknown;
    if (AudioHardwareCreateProcessTap(description, &tap) != noErr || tap == kAudioObjectUnknown) return nil;
    *outTapID = tap;
    return uuid.UUIDString;
}

/// Destroys a tap made by ScribeCreateMonoGlobalTap. Harmless for 0.
static inline void ScribeDestroyTap(AudioObjectID tapID)
    NS_SWIFT_NAME(scribeDestroyTap(_:))
    API_AVAILABLE(macos(14.4)) {
    if (tapID != kAudioObjectUnknown) {
        AudioHardwareDestroyProcessTap(tapID);
    }
}

NS_ASSUME_NONNULL_END

#endif
