#
# Copyright (c) 2026, Prabal Patra. All rights reserved.
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.
#

ifndef QCONFIG
QCONFIG=qconfig.mk
endif
include $(QCONFIG)

define PINFO
PINFO DESCRIPTION=Priority inversion demo for ichnos: mutex, semaphore and message-passing modes
endef

NAME = ichnos-demo
INSTALLDIR = usr/bin
USEFILE = $(PROJECT_ROOT)/ichnos-demo.use
EXTRA_SRCVPATH = $(PROJECT_ROOT)/src

CXXFLAGS += -std=c++20 -D_QNX_SOURCE -D_FORTIFY_SOURCE=2 -O2 -Wall -Wextra -Wshadow -Werror

include $(MKFILES_ROOT)/qmacros.mk
include $(MKFILES_ROOT)/qtargets.mk
